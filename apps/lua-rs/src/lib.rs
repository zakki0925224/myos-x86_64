#![no_std]

extern crate alloc;

pub mod ffi {
    #![allow(non_upper_case_globals)]
    #![allow(non_camel_case_types)]
    #![allow(non_snake_case)]
    #![allow(dead_code)]

    include!(concat!(env!("OUT_DIR"), "/bindings.rs"));
}

mod value;

pub use value::{Table, Value};

use alloc::{ffi::CString, format, string::String};
use core::{ffi::c_int, fmt, ptr};
use ffi::*;

const LUA_REGISTRYINDEX: c_int = -(c_int::MAX / 2 + 1000);
const MAX_DEPTH: usize = 16;

pub mod libs {
    use core::ffi::c_int;

    pub const BASE: c_int = 1 << 0; // order of stdlibs in linit.c
    pub const PACKAGE: c_int = 1 << 1;
    pub const COROUTINE: c_int = 1 << 2;
    pub const DEBUG: c_int = 1 << 3;
    pub const IO: c_int = 1 << 4;
    pub const OS: c_int = 1 << 5;
    pub const STRING: c_int = 1 << 6;
    pub const TABLE: c_int = 1 << 7;
    pub const UTF8: c_int = 1 << 8;
    pub const NET: c_int = 1 << 9;
    pub const ALL: c_int = !0;
    pub const CONFIG: c_int = BASE | STRING | TABLE | UTF8;
}

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    NewStateFailed,
    InvalidName,
    File(String),
    Syntax(String),
    Runtime(String),
    Memory,
    TooDeep,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NewStateFailed => write!(f, "failed to create lua state"),
            Error::InvalidName => write!(f, "name contains NUL"),
            Error::File(msg) | Error::Syntax(msg) | Error::Runtime(msg) => write!(f, "{}", msg),
            Error::Memory => write!(f, "not enough memory"),
            Error::TooDeep => write!(f, "table nesting too deep"),
        }
    }
}

pub type Result<T> = core::result::Result<T, Error>;

pub struct Lua {
    state: *mut lua_State,
}

impl Drop for Lua {
    fn drop(&mut self) {
        unsafe { lua_close(self.state) };
    }
}

impl Lua {
    pub fn new() -> Result<Self> {
        Self::with_libs(libs::CONFIG)
    }

    pub fn with_libs(libs: c_int) -> Result<Self> {
        let state = unsafe { luaL_newstate() };
        if state.is_null() {
            return Err(Error::NewStateFailed);
        }

        unsafe { luaL_openselectedlibs(state, libs, 0) };
        Ok(Self { state })
    }

    pub fn exec(&mut self, chunk: &[u8], name: &str) -> Result<()> {
        let name = CString::new(format!("={}", name)).map_err(|_| Error::InvalidName)?;
        let status = unsafe {
            luaL_loadbufferx(
                self.state,
                chunk.as_ptr() as *const _,
                chunk.len() as _,
                name.as_ptr(),
                c"t".as_ptr(),
            )
        };
        self.call_loaded(status)
    }

    pub fn exec_file(&mut self, path: &str) -> Result<()> {
        let path = CString::new(path).map_err(|_| Error::InvalidName)?;
        let status = unsafe { luaL_loadfilex(self.state, path.as_ptr(), c"t".as_ptr()) };
        self.call_loaded(status)
    }

    pub fn global(&self, name: &str) -> Result<Value> {
        let l = self.state;
        unsafe {
            lua_rawgeti(l, LUA_REGISTRYINDEX, LUA_RIDX_GLOBALS as lua_Integer);
            lua_pushlstring(l, name.as_ptr() as *const _, name.len() as _);
            lua_rawget(l, -2);
            let value = self.read_value(-1, 0);
            lua_settop(l, -3);
            value
        }
    }

    fn call_loaded(&mut self, status: c_int) -> Result<()> {
        if status != LUA_OK {
            return Err(unsafe { self.pop_error(status) });
        }

        let status = unsafe { lua_pcallk(self.state, 0, 0, 0, 0, None) };
        if status != LUA_OK {
            return Err(unsafe { self.pop_error(status) });
        }

        Ok(())
    }

    unsafe fn pop_error(&mut self, status: c_int) -> Error {
        let msg = match lua_type(self.state, -1) {
            LUA_TSTRING => self.read_string(-1),
            t => format!("(error object is a {} value)", self.type_name(t)),
        };
        lua_settop(self.state, -2);

        match status {
            LUA_ERRSYNTAX => Error::Syntax(msg),
            LUA_ERRMEM => Error::Memory,
            LUA_ERRFILE => Error::File(msg),
            _ => Error::Runtime(msg),
        }
    }

    unsafe fn read_value(&self, idx: c_int, depth: usize) -> Result<Value> {
        let l = self.state;
        let value = match lua_type(l, idx) {
            LUA_TNONE | LUA_TNIL => Value::Nil,
            LUA_TBOOLEAN => Value::Boolean(lua_toboolean(l, idx) != 0),
            LUA_TNUMBER => Value::Integer(lua_tointegerx(l, idx, ptr::null_mut())),
            LUA_TSTRING => Value::String(self.read_string(idx)),
            LUA_TTABLE => Value::Table(self.read_table(idx, depth)?),
            t => Value::Other(String::from(self.type_name(t))),
        };
        Ok(value)
    }

    unsafe fn read_table(&self, idx: c_int, depth: usize) -> Result<Table> {
        if depth >= MAX_DEPTH {
            return Err(Error::TooDeep);
        }

        let l = self.state;
        if lua_checkstack(l, 2) == 0 {
            return Err(Error::Memory);
        }

        let idx = lua_absindex(l, idx);
        let mut table = Table::new();
        lua_pushnil(l);
        while lua_next(l, idx) != 0 {
            let entry = self
                .read_value(-2, depth + 1)
                .and_then(|k| Ok((k, self.read_value(-1, depth + 1)?)));
            lua_settop(l, -2);

            match entry {
                Ok((k, v)) => table.push(k, v),
                Err(e) => {
                    lua_settop(l, -2);
                    return Err(e);
                }
            }
        }

        Ok(table)
    }

    unsafe fn read_string(&self, idx: c_int) -> String {
        let mut len = 0;
        let ptr = lua_tolstring(self.state, idx, &mut len);
        if ptr.is_null() {
            return String::new();
        }

        let bytes = core::slice::from_raw_parts(ptr as *const u8, len as usize);
        String::from_utf8_lossy(bytes).into_owned()
    }

    unsafe fn type_name(&self, t: c_int) -> &'static str {
        let name = core::ffi::CStr::from_ptr(lua_typename(self.state, t));
        name.to_str().unwrap_or("?")
    }
}

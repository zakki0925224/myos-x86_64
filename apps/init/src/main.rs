#![no_std]
#![no_main]

extern crate alloc;

use alloc::{ffi::CString, format, string::String, vec::Vec};
use libc_rs::*;
use lua_rs::{Lua, Value};

const RC_LUA_PATH: &str = "/mnt/initramfs/rc.lua";

struct Service {
    name: String,
    cmd: String,
    required: bool,
    background: bool,
}

enum Outcome {
    Continue,
    Halt,
}

fn wtermsig(status: i32) -> i32 {
    status & 0x7f
}

fn wexitstatus(status: i32) -> i32 {
    (status >> 8) & 0xff
}

fn halt() -> ! {
    loop {
        unsafe { sleep(1) };
    }
}

fn parse_service(value: &Value) -> Option<Service> {
    let text = |key| value.get(key).and_then(Value::as_str).map(String::from);
    let flag = |key| value.get(key).and_then(Value::as_bool).unwrap_or(false);

    let cmd = text("cmd").filter(|c| !c.is_empty())?;
    Some(Service {
        name: text("name").unwrap_or_default(),
        cmd,
        required: flag("required"),
        background: flag("background"),
    })
}

fn load_services(path: &str) -> core::result::Result<Vec<Service>, String> {
    let mut lua = Lua::new().map_err(|e| format!("{}", e))?;
    lua.exec_file(path).map_err(|e| format!("rc.lua error: {}", e))?;

    let services = lua
        .global("services")
        .map_err(|e| format!("rc.lua error: {}", e))?;
    let table = services
        .as_table()
        .ok_or_else(|| String::from("rc.lua has no 'services' table"))?;

    let services: Vec<Service> = table.array().filter_map(parse_service).collect();
    if services.is_empty() {
        return Err(String::from("rc.lua has no valid service"));
    }

    Ok(services)
}

fn start_service(svc: &Service) -> Outcome {
    println!("init: starting {}", svc.name);

    let Ok(cmd) = CString::new(svc.cmd.as_str()) else {
        println!("init: failed to start {}", svc.name);
        return if svc.required { Outcome::Halt } else { Outcome::Continue };
    };

    if svc.background {
        let mut pipefd = [-1; 3];
        let pid = unsafe { sys_exec(cmd.as_ptr(), pipefd.as_mut_ptr()) };
        if pid == -1 {
            println!("init: failed to start {}", svc.name);
        } else {
            println!("init: started {} in background (pid {})", svc.name, pid);
        }
        return Outcome::Continue;
    }

    let status = unsafe { system(cmd.as_ptr()) };
    if status == -1 || (wtermsig(status) == 0 && wexitstatus(status) == 127) {
        println!("init: failed to start {}", svc.name);
        return if svc.required { Outcome::Halt } else { Outcome::Continue };
    }

    if wtermsig(status) != 0 {
        println!("init: {} killed by signal {}", svc.name, wtermsig(status));
    } else {
        println!("init: {} exited with {}", svc.name, wexitstatus(status));
    }

    if svc.required && status != 0 {
        println!("init: required service '{}' failed, halting", svc.name);
        return Outcome::Halt;
    }

    Outcome::Continue
}

#[unsafe(no_mangle)]
pub fn _start() {
    let _args = parse_args!();

    let services = match load_services(RC_LUA_PATH) {
        Ok(services) => services,
        Err(e) => {
            println!("init: {}", e);
            println!("init: failed to load services from {}, halting", RC_LUA_PATH);
            halt();
        }
    };

    for svc in &services {
        if let Outcome::Halt = start_service(svc) {
            break;
        }
    }

    halt();
}

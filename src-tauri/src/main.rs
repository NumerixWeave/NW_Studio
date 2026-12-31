// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use numerixweave_studio_lib::agent::{door, relay};

fn main() {
    // An agent program starts Studio in this form as its MCP server. It opens no window.
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().is_some_and(|first| first == door::RELAY) {
        let connected = match arguments.next() {
            Some(socket) => door::relay(&socket),
            None => relay::run(),
        };
        std::process::exit(i32::from(!connected));
    }
    numerixweave_studio_lib::run()
}

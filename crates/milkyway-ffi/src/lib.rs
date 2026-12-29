use std::sync::OnceLock;

use milkyway::Server;

static SERVER: OnceLock<Server> = OnceLock::new();

fn server() -> &'static Server {
    SERVER.get_or_init(Server::new)
}

#[no_mangle]
pub extern "C" fn milkyway_start() -> i32 {
    if server().start() {
        0
    } else {
        1
    }
}

#[no_mangle]
pub extern "C" fn milkyway_stop() -> i32 {
    if server().stop() {
        0
    } else {
        1
    }
}

#[no_mangle]
pub extern "C" fn milkyway_is_running() -> i32 {
    if server().is_running() {
        1
    } else {
        0
    }
}

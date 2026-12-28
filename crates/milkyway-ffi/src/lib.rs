use std::sync::OnceLock;

use milkyway::Server;

static SERVER: OnceLock<Server> = OnceLock::new();

fn server() -> &'static Server {
    SERVER.get_or_init(Server::new)
}

#[no_mangle]
pub extern "C" fn milkyway_start() -> i32 {
    i32::from(!server().start())
}

#[no_mangle]
pub extern "C" fn milkyway_stop() -> i32 {
    i32::from(!server().stop())
}

#[no_mangle]
pub extern "C" fn milkyway_is_running() -> i32 {
    i32::from(server().is_running())
}

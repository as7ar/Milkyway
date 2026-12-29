use std::ffi::{CStr, c_char};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use milkyway::{ServerConfig, ServerRuntime};
use tokio::runtime::Builder;
use tokio::sync::watch;

struct RuntimeHandle {
    shutdown: watch::Sender<bool>,
    thread: JoinHandle<std::result::Result<(), String>>,
    local_addr: SocketAddr,
}

static SERVER: OnceLock<Mutex<Option<RuntimeHandle>>> = OnceLock::new();

fn server() -> &'static Mutex<Option<RuntimeHandle>> {
    SERVER.get_or_init(|| Mutex::new(None))
}

unsafe fn read_c_string(pointer: *const c_char) -> std::result::Result<String, ()> {
    if pointer.is_null() {
        return Err(());
    }
    unsafe { CStr::from_ptr(pointer) }
        .to_str()
        .map(str::to_owned)
        .map_err(|_| ())
}

#[no_mangle]
<<<<<<< HEAD
pub extern "C" fn milkyway_start() -> i32 {
    if server().start() {
        0
    } else {
        1
=======
pub unsafe extern "C" fn milkyway_start_with_config(
    bind_address: *const c_char,
    identity_path: *const c_char,
    allow_unauthenticated: u32,
) -> i32 {
    let bind_address = match unsafe { read_c_string(bind_address) } {
        Ok(value) => value,
        Err(()) => return 2,
    };
    let identity_path = match unsafe { read_c_string(identity_path) } {
        Ok(value) => value,
        Err(()) => return 2,
    };
    let bind_address = match bind_address.parse::<SocketAddr>() {
        Ok(value) => value,
        Err(_) => return 2,
    };
    let config = ServerConfig::from_bind_address(
        bind_address,
        PathBuf::from(identity_path),
        allow_unauthenticated != 0,
    );
    let mut state = server().lock().unwrap_or_else(|poisoned| poisoned.into_inner());

    if state.as_ref().is_some_and(|handle| !handle.thread.is_finished()) {
        return 1;
    }
    if let Some(previous) = state.take() {
        let _ = previous.thread.join();
    }

    let (shutdown, shutdown_rx) = watch::channel(false);
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let thread = match thread::Builder::new()
        .name("milkyway-server-runtime".to_owned())
        .spawn(move || {
            let runtime = match Builder::new_multi_thread().enable_all().build() {
                Ok(runtime) => runtime,
                Err(error) => {
                    let message = error.to_string();
                    let _ = ready_tx.send(Err(message.clone()));
                    return Err(message);
                }
            };

            runtime.block_on(async move {
                let server = match ServerRuntime::bind(config).await {
                    Ok(server) => server,
                    Err(error) => {
                        let message = error.to_string();
                        let _ = ready_tx.send(Err(message.clone()));
                        return Err(message);
                    }
                };
                let local_addr = server.local_addr();
                let _ = ready_tx.send(Ok(local_addr));
                server.run(shutdown_rx).await.map_err(|error| error.to_string())
            })
        }) {
        Ok(thread) => thread,
        Err(_) => return 3,
    };

    match ready_rx.recv_timeout(Duration::from_secs(15)) {
        Ok(Ok(local_addr)) => {
            *state = Some(RuntimeHandle {
                shutdown,
                thread,
                local_addr,
            });
            0
        }
        Ok(Err(_)) | Err(mpsc::RecvTimeoutError::Disconnected) => {
            let _ = thread.join();
            3
        }
        Err(mpsc::RecvTimeoutError::Timeout) => {
            let _ = shutdown.send(true);
            drop(thread);
            3
        }
>>>>>>> f366c05adb4bac7e52180fc365a910dfb86e86be
    }
}

#[no_mangle]
pub extern "C" fn milkyway_stop() -> i32 {
<<<<<<< HEAD
    if server().stop() {
        0
    } else {
        1
=======
    let handle = {
        let mut state = server().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        state.take()
    };
    let Some(handle) = handle else {
        return 1;
    };

    let _ = handle.shutdown.send(true);
    match handle.thread.join() {
        Ok(Ok(())) => 0,
        Ok(Err(_)) | Err(_) => 2,
>>>>>>> f366c05adb4bac7e52180fc365a910dfb86e86be
    }
}

#[no_mangle]
pub extern "C" fn milkyway_is_running() -> i32 {
<<<<<<< HEAD
    if server().is_running() {
=======
    let state = server().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if state.as_ref().is_some_and(|handle| !handle.thread.is_finished()) {
>>>>>>> f366c05adb4bac7e52180fc365a910dfb86e86be
        1
    } else {
        0
    }
<<<<<<< HEAD
=======
}

#[no_mangle]
pub extern "C" fn milkyway_bound_port() -> u32 {
    let state = server().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    state.as_ref().map(|handle| u32::from(handle.local_addr.port())).unwrap_or(0)
}


#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;
    use tempfile::tempdir;

    #[test]
    fn starts_and_stops_runtime_through_ffi() {
        let directory = tempdir().unwrap();
        let bind_address = CString::new("127.0.0.1:0").unwrap();
        let identity_path = CString::new(
            directory
                .path()
                .join("server_identity_key.pem")
                .to_string_lossy()
                .as_bytes(),
        )
        .unwrap();

        let result = unsafe {
            milkyway_start_with_config(
                bind_address.as_ptr(),
                identity_path.as_ptr(),
                1,
            )
        };
        assert_eq!(result, 0);
        assert_eq!(milkyway_is_running(), 1);
        assert_ne!(milkyway_bound_port(), 0);

        assert_eq!(milkyway_stop(), 0);
        assert_eq!(milkyway_is_running(), 0);
        assert_eq!(milkyway_bound_port(), 0);
    }
>>>>>>> f366c05adb4bac7e52180fc365a910dfb86e86be
}

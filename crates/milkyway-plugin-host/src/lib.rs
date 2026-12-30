use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::thread::{self, JoinHandle};

use jni::objects::{JClass, JObjectArray, JString, JValue};
use jni::sys::jint;
use jni::{InitArgsBuilder, JNIEnv, JNIVersion, JavaVM, NativeMethod};
use tokio::sync::{mpsc, oneshot};

const HOST_CLASS: &str = "kr/asxar/milkyway/runtime/PluginHost";
const COMMAND_CAPACITY: usize = 1024;

pub type ActionSink = Box<dyn Fn(PluginAction) + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginAction {
    Message { target: Option<String>, text: String },
    Kick { xuid: String, reason: String },
    SetBlock { position: [i32; 3], block: String },
}

static SINK: OnceLock<ActionSink> = OnceLock::new();

#[derive(Debug, thiserror::Error)]
pub enum PluginHostError {
    #[error("plugin runtime directory has no jar files: {0}")]
    MissingRuntime(PathBuf),
    #[error("failed to start the JVM: {0}")]
    Jvm(String),
    #[error("a plugin host is already running in this process")]
    AlreadyRunning,
}

enum Command {
    Join(String, String),
    Quit(String),
    Chat(String, String, oneshot::Sender<Option<String>>),
    Execute(String, String, oneshot::Sender<bool>),
    Shutdown,
}

pub struct PluginHost {
    commands: mpsc::Sender<Command>,
    thread: Option<JoinHandle<()>>,
    registered: Vec<(String, String)>,
}

impl PluginHost {
    pub fn start(runtime: &Path, plugins: &Path, sink: ActionSink) -> Result<Self, PluginHostError> {
        let classpath = classpath(runtime)?;
        SINK.set(sink).map_err(|_| PluginHostError::AlreadyRunning)?;
        let plugins = plugins.to_string_lossy().into_owned();
        let (commands, receiver) = mpsc::channel(COMMAND_CAPACITY);
        let (ready, started) = std::sync::mpsc::channel();
        let thread = thread::Builder::new()
            .name("milkyway-plugins".to_owned())
            .spawn(move || run(classpath, plugins, receiver, ready))
            .map_err(|error| PluginHostError::Jvm(error.to_string()))?;
        let registered = started
            .recv()
            .map_err(|_| PluginHostError::Jvm("plugin thread stopped during startup".to_owned()))??;
        Ok(Self {
            commands,
            thread: Some(thread),
            registered,
        })
    }

    pub fn commands(&self) -> &[(String, String)] {
        &self.registered
    }

    pub async fn execute(&self, xuid: &str, line: &str) -> bool {
        let (reply, response) = oneshot::channel();
        let command = Command::Execute(xuid.to_owned(), line.to_owned(), reply);
        if self.commands.send(command).await.is_err() {
            return false;
        }
        response.await.unwrap_or(false)
    }

    pub async fn join(&self, xuid: &str, name: &str) {
        let _ = self.commands.send(Command::Join(xuid.to_owned(), name.to_owned())).await;
    }

    pub async fn quit(&self, xuid: &str) {
        let _ = self.commands.send(Command::Quit(xuid.to_owned())).await;
    }

    pub async fn chat(&self, xuid: &str, message: &str) -> Option<String> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(Command::Chat(xuid.to_owned(), message.to_owned(), reply))
            .await
            .ok()?;
        response.await.ok()?
    }
}

impl Drop for PluginHost {
    fn drop(&mut self) {
        let commands = self.commands.clone();
        let thread = self.thread.take();
        let stopper = thread::spawn(move || {
            let _ = commands.blocking_send(Command::Shutdown);
            if let Some(thread) = thread {
                let _ = thread.join();
            }
        });
        let _ = stopper.join();
    }
}

fn classpath(runtime: &Path) -> Result<String, PluginHostError> {
    let missing = || PluginHostError::MissingRuntime(runtime.to_owned());
    let jars = std::fs::read_dir(runtime)
        .map_err(|_| missing())?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|extension| extension == "jar"))
        .collect::<Vec<_>>();
    if jars.is_empty() {
        return Err(missing());
    }
    let joined = std::env::join_paths(jars).map_err(|error| PluginHostError::Jvm(error.to_string()))?;
    Ok(joined.to_string_lossy().into_owned())
}

fn boot(classpath: &str) -> Result<JavaVM, String> {
    let arguments = InitArgsBuilder::new()
        .version(JNIVersion::V8)
        .option(format!("-Djava.class.path={classpath}"))
        .option("-Xrs")
        .build()
        .map_err(|error| error.to_string())?;
    JavaVM::new(arguments).map_err(|error| error.to_string())
}

fn load(env: &mut JNIEnv<'_>, plugins: &str) -> jni::errors::Result<Vec<(String, String)>> {
    let class = env.find_class(HOST_CLASS)?;
    env.register_native_methods(
        &class,
        &[
            NativeMethod {
                name: "send".into(),
                sig: "(Ljava/lang/String;Ljava/lang/String;)V".into(),
                fn_ptr: send as *mut c_void,
            },
            NativeMethod {
                name: "kickPlayer".into(),
                sig: "(Ljava/lang/String;Ljava/lang/String;)V".into(),
                fn_ptr: kick as *mut c_void,
            },
            NativeMethod {
                name: "placeBlock".into(),
                sig: "(IIILjava/lang/String;)V".into(),
                fn_ptr: place_block as *mut c_void,
            },
        ],
    )?;
    let directory = env.new_string(plugins)?;
    env.call_static_method(&class, "load", "(Ljava/lang/String;)V", &[JValue::Object(&directory)])?;
    let entries = env
        .call_static_method(&class, "commands", "()[Ljava/lang/String;", &[])?
        .l()?;
    let entries = JObjectArray::from(entries);
    let mut commands = Vec::new();
    for index in 0..env.get_array_length(&entries)? {
        let entry = JString::from(env.get_object_array_element(&entries, index)?);
        let entry = String::from(env.get_string(&entry)?);
        let (name, description) = entry.split_once('\t').unwrap_or((&entry, ""));
        commands.push((name.to_owned(), description.to_owned()));
    }
    Ok(commands)
}

fn run(
    classpath: String,
    plugins: String,
    mut commands: mpsc::Receiver<Command>,
    ready: std::sync::mpsc::Sender<Result<Vec<(String, String)>, PluginHostError>>,
) {
    let vm = match boot(&classpath) {
        Ok(vm) => vm,
        Err(error) => {
            let _ = ready.send(Err(PluginHostError::Jvm(error)));
            return;
        }
    };
    let mut env = match vm.attach_current_thread_permanently() {
        Ok(env) => env,
        Err(error) => {
            let _ = ready.send(Err(PluginHostError::Jvm(error.to_string())));
            return;
        }
    };
    let registered = match load(&mut env, &plugins) {
        Ok(registered) => registered,
        Err(error) => {
            let _ = env.exception_describe();
            let _ = ready.send(Err(PluginHostError::Jvm(error.to_string())));
            return;
        }
    };
    let _ = ready.send(Ok(registered));

    while let Some(command) = commands.blocking_recv() {
        if matches!(command, Command::Shutdown) {
            break;
        }
        if let Err(error) = env.with_local_frame(16, |env| dispatch(env, command)) {
            tracing::warn!(%error, "plugin callback failed");
            let _ = env.exception_describe();
            let _ = env.exception_clear();
        }
    }
    if let Err(error) = env.call_static_method(HOST_CLASS, "shutdown", "()V", &[]) {
        tracing::warn!(%error, "plugin shutdown failed");
    }
}

fn dispatch(env: &mut JNIEnv<'_>, command: Command) -> jni::errors::Result<()> {
    match command {
        Command::Join(xuid, name) => {
            let xuid = env.new_string(xuid)?;
            let name = env.new_string(name)?;
            env.call_static_method(
                HOST_CLASS,
                "join",
                "(Ljava/lang/String;Ljava/lang/String;)V",
                &[JValue::Object(&xuid), JValue::Object(&name)],
            )?;
        }
        Command::Quit(xuid) => {
            let xuid = env.new_string(xuid)?;
            env.call_static_method(HOST_CLASS, "quit", "(Ljava/lang/String;)V", &[JValue::Object(&xuid)])?;
        }
        Command::Chat(xuid, message, reply) => {
            let xuid = env.new_string(xuid)?;
            let message = env.new_string(message)?;
            let result = env
                .call_static_method(
                    HOST_CLASS,
                    "chat",
                    "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
                    &[JValue::Object(&xuid), JValue::Object(&message)],
                )?
                .l()?;
            let result = if result.is_null() {
                None
            } else {
                Some(env.get_string(&JString::from(result))?.into())
            };
            let _ = reply.send(result);
        }
        Command::Execute(xuid, line, reply) => {
            let xuid = env.new_string(xuid)?;
            let line = env.new_string(line)?;
            let handled = env
                .call_static_method(
                    HOST_CLASS,
                    "execute",
                    "(Ljava/lang/String;Ljava/lang/String;)Z",
                    &[JValue::Object(&xuid), JValue::Object(&line)],
                )?
                .z()?;
            let _ = reply.send(handled);
        }
        Command::Shutdown => {}
    }
    Ok(())
}

fn read(env: &mut JNIEnv<'_>, value: &JString<'_>) -> Option<String> {
    if value.is_null() {
        return None;
    }
    env.get_string(value).ok().map(String::from)
}

fn emit(action: PluginAction) {
    if let Some(sink) = SINK.get() {
        sink(action);
    }
}

extern "system" fn send<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    target: JString<'local>,
    message: JString<'local>,
) {
    let target = read(&mut env, &target);
    if let Some(text) = read(&mut env, &message) {
        emit(PluginAction::Message { target, text });
    }
}

extern "system" fn kick<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    xuid: JString<'local>,
    reason: JString<'local>,
) {
    let (Some(xuid), Some(reason)) = (read(&mut env, &xuid), read(&mut env, &reason)) else {
        return;
    };
    emit(PluginAction::Kick { xuid, reason });
}

extern "system" fn place_block<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    x: jint,
    y: jint,
    z: jint,
    block: JString<'local>,
) {
    if let Some(block) = read(&mut env, &block) {
        emit(PluginAction::SetBlock {
            position: [x, y, z],
            block,
        });
    }
}

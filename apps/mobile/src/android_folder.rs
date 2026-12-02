//! The Activity returns a persisted tree grant. Attach each catalog or editor
//! thread to the VM for the duration of its `ContentResolver` call.
use datalith_vault::source::provider::{Attributes, DocumentProvider, IndexDirectory, Mount};
use futures_channel::oneshot;
use jni::{
    JNIEnv, JavaVM,
    objects::{JByteArray, JClass, JObject, JString, JValue},
};
use std::{
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

type PickResult = anyhow::Result<Option<String>>;
static PICKER: Mutex<Option<oneshot::Sender<PickResult>>> = Mutex::new(None);
/// The running `DatalithActivity`, registered from its `onCreate`.
static ACTIVITY: Mutex<Option<jni::objects::GlobalRef>> = Mutex::new(None);

#[unsafe(no_mangle)]
extern "system" fn Java_build_mycelium_datalith_DatalithActivity_attach(
    env: JNIEnv<'_>,
    _class: JClass<'_>,
    activity: JObject<'_>,
) {
    if let Ok(reference) = env.new_global_ref(activity) {
        *ACTIVITY
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(reference);
    }
}

/// Runs `f` with the Activity, which hosts dialogs, pickers and system bars.
/// The JNI context GPUI exposes is the Application, which has none of them.
fn activity<T>(
    f: impl FnOnce(&mut JNIEnv<'_>, &JObject<'_>) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let context = ndk_context::android_context();
    // android-activity owns both the VM and global Activity reference until shutdown.
    let vm = unsafe { JavaVM::from_raw(context.vm().cast()) }?;
    let mut env = vm.attach_current_thread()?;
    let registered = ACTIVITY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    env.with_local_frame(16, |env| {
        let fallback = unsafe { JObject::from_raw(context.context().cast()) };
        let object: &JObject<'_> = registered.as_ref().map_or(&fallback, |r| r.as_obj());
        let result = f(env, object);
        if env.exception_check()? {
            let error = env.exception_occurred()?;
            env.exception_clear()?;
            let string = JString::from(
                env.call_method(error, "toString", "()Ljava/lang/String;", &[])?
                    .l()?,
            );
            anyhow::bail!("{}", env.get_string(&string)?.to_string_lossy());
        }
        result
    })
}
pub fn pick() -> anyhow::Result<oneshot::Receiver<PickResult>> {
    let (tx, rx) = oneshot::channel();
    {
        let mut picker = PICKER
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        anyhow::ensure!(picker.is_none(), "Folder picker already open");
        *picker = Some(tx);
    }
    if let Err(error) = activity(|env, app| {
        env.call_method(app, "chooseVault", "()V", &[])?;
        Ok(())
    }) {
        PICKER
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        return Err(error);
    }
    Ok(rx)
}
#[unsafe(no_mangle)]
extern "system" fn Java_build_mycelium_datalith_DatalithActivity_folderPicked(
    mut env: JNIEnv<'_>,
    _: JClass<'_>,
    uri: JString<'_>,
    error: JString<'_>,
) {
    let result = (|| -> PickResult {
        if !error.is_null() {
            anyhow::bail!("{}", env.get_string(&error)?.to_string_lossy());
        }
        Ok(if uri.is_null() {
            None
        } else {
            Some(env.get_string(&uri)?.into())
        })
    })();
    let waiting = PICKER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    if let Some(tx) = waiting {
        let _ = tx.send(result);
    }
}
#[derive(Clone)]
struct Provider(String);
impl Provider {
    fn operation(
        &self,
        op: &str,
        path: &Path,
        to: Option<&Path>,
        expected: Option<&[u8]>,
        content: Option<&[u8]>,
    ) -> io::Result<Vec<u8>> {
        let path = path
            .to_str()
            .ok_or_else(|| io::Error::other("Invalid document name"))?;
        self.request(
            op,
            path,
            to.and_then(Path::to_str).unwrap_or(""),
            expected,
            content,
        )
    }

    fn request(
        &self,
        op: &str,
        path: &str,
        to: &str,
        expected: Option<&[u8]>,
        content: Option<&[u8]>,
    ) -> io::Result<Vec<u8>> {
        activity(|env, app| {
            let grant = env.new_string(&self.0)?;
            let operation = env.new_string(op)?;
            let path = env.new_string(path)?;
            let destination = env.new_string(to)?;
            let expected = match expected {
                Some(bytes) => JObject::from(env.byte_array_from_slice(bytes)?),
                None => JObject::null(),
            };
            let content = match content {
                Some(bytes) => JObject::from(env.byte_array_from_slice(bytes)?),
                None => JObject::null(),
            };
            let arguments = [
                &*grant,
                &*operation,
                &*path,
                &*destination,
                &expected,
                &content,
            ]
            .map(JValue::Object);
            let result = env.call_method(app, "vaultOperation",
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[B[B)[B",
                &arguments)?.l()?;
            Ok(env.convert_byte_array(JByteArray::from(result))?)
        })
        .map_err(io::Error::other)
    }
}
struct ListedDirectory {
    provider: Provider,
    files: std::collections::HashMap<String, (String, Attributes)>,
}
impl IndexDirectory for ListedDirectory {
    fn attributes(&self, name: &str) -> Option<Attributes> {
        self.files.get(name).map(|(_, attributes)| *attributes)
    }
    fn read(&self, name: &str) -> io::Result<Vec<u8>> {
        let (id, _) = self.files.get(name).ok_or(io::ErrorKind::NotFound)?;
        self.provider.request("readListed", id, "", None, None)
    }
}
impl DocumentProvider for Provider {
    fn index_directory(&self, directory: &Path) -> io::Result<Option<Box<dyn IndexDirectory>>> {
        let rows: Vec<(String, String, i64, i64)> = serde_json::from_slice(&self.operation(
            "indexDirectory",
            directory,
            None,
            None,
            None,
        )?)
        .map_err(io::Error::other)?;
        let files = rows
            .into_iter()
            .map(|(name, id, size, modified)| {
                let attributes = Attributes {
                    size,
                    modified_ns: modified.saturating_mul(1_000_000),
                    created_ns: 0,
                };
                (name, (id, attributes))
            })
            .collect();
        Ok(Some(Box::new(ListedDirectory {
            provider: self.clone(),
            files,
        })))
    }

    fn attributes(&self, p: &Path) -> io::Result<Attributes> {
        let [size, modified_ms]: [i64; 2] =
            serde_json::from_slice(&self.operation("attributes", p, None, None, None)?)
                .map_err(io::Error::other)?;
        Ok(Attributes {
            size,
            modified_ns: modified_ms.saturating_mul(1_000_000),
            created_ns: 0,
        })
    }
    fn list(&self, p: &Path) -> io::Result<Vec<String>> {
        serde_json::from_slice(&self.operation("list", p, None, None, None)?)
            .map_err(io::Error::other)
    }
    fn list_with_types(&self, directory: &Path) -> io::Result<Vec<(String, bool)>> {
        serde_json::from_slice(&self.operation("listWithTypes", directory, None, None, None)?)
            .map_err(io::Error::other)
    }
    fn is_directory(&self, p: &Path) -> io::Result<bool> {
        Ok(self.operation("directory", p, None, None, None)? == [1])
    }
    fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
        self.operation("read", p, None, None, None)
    }
    fn save(&self, p: &Path, base: Option<&[u8]>, data: &[u8]) -> io::Result<()> {
        self.operation("save", p, None, base, Some(data)).map(drop)
    }
    fn mkdir(&self, p: &Path) -> io::Result<()> {
        self.operation("mkdir", p, None, None, None).map(drop)
    }
    fn rename(&self, a: &Path, b: &Path) -> io::Result<()> {
        self.operation("rename", a, Some(b), None, None).map(drop)
    }
}
pub struct Folder {
    pub path: PathBuf,
    pub label: String,
    pub bookmark: String,
    _mount: Mount,
}
impl Folder {
    pub fn resolve(grant: &str) -> anyhow::Result<Self> {
        let provider = Arc::new(Provider(grant.into()));
        anyhow::ensure!(
            provider.is_directory(Path::new(""))?,
            "The granted folder is unavailable"
        );
        let label =
            String::from_utf8(provider.operation("name", Path::new(""), None, None, None)?)?;
        let mount = Mount::new(
            &datalith_vault::draft::storage_key(grant.as_bytes()),
            provider,
        )?;
        Ok(Self {
            path: mount.root().to_owned(),
            bookmark: grant.into(),
            _mount: mount,
            label,
        })
    }
}

pub fn release(grant: &str) -> anyhow::Result<()> {
    activity(|env, app| {
        let grant = env.new_string(grant)?;
        env.call_method(
            app,
            "forgetVault",
            "(Ljava/lang/String;)V",
            &[JValue::Object(&grant)],
        )?;
        Ok(())
    })
}

/// Gives the status and navigation bars the theme background, with dark icons
/// on a light theme so the clock and battery stay readable.
///
/// Called on every render: it does nothing until the colors change, and keeps
/// trying while the Activity is not yet the JNI context during startup.
pub fn set_system_bars(background: gpui_kit::Hsla, light: bool) {
    static APPLIED: Mutex<Option<(u32, bool)>> = Mutex::new(None);
    let rgba: u32 = gpui_kit::Rgba::from(background).into();
    let mut applied = APPLIED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if *applied == Some((rgba, light)) {
        return;
    }
    // Android colors are ARGB.
    let argb = i32::from_be_bytes(rgba.rotate_right(8).to_be_bytes());
    let result = activity(|env, app| {
        env.call_method(
            app,
            "setSystemBars",
            "(IZ)V",
            &[JValue::Int(argb), JValue::Bool(u8::from(light))],
        )?;
        Ok(())
    });
    if result.is_ok() {
        *applied = Some((rgba, light));
    }
}

/// Lets the splash screen go: GPUI drew its first frame.
pub fn content_drawn() -> anyhow::Result<()> {
    activity(|env, app| {
        env.call_method(app, "contentDrawn", "()V", &[])?;
        Ok(())
    })
}

/// Sends the app to the background, as the system Back does on a launcher
/// screen. The Activity stays alive: GPUI cannot build its App a second time
/// in the same process, so the Activity must not be finished and recreated.
pub fn leave_app() -> anyhow::Result<()> {
    activity(|env, app| {
        env.call_method(app, "moveTaskToBack", "(Z)Z", &[JValue::Bool(1)])?;
        Ok(())
    })
}

/// The body text size for Android's font size setting, in points.
pub fn preferred_text_size() -> anyhow::Result<f32> {
    activity(|env, app| Ok(env.call_method(app, "preferredTextSize", "()F", &[])?.f()?))
}

/// True once: the first time the Activity reports the system text size.
pub fn text_size_first_available() -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static SIZED: AtomicBool = AtomicBool::new(false);
    !SIZED.load(Ordering::Relaxed)
        && preferred_text_size().is_ok()
        && !SIZED.swap(true, Ordering::Relaxed)
}

/// Calls a `void` method of the Activity that takes one string, or none.
pub fn call_activity(method: &str, argument: Option<&str>) -> anyhow::Result<()> {
    activity(|env, app| {
        match argument {
            Some(text) => {
                let text = env.new_string(text)?;
                env.call_method(
                    app,
                    method,
                    "(Ljava/lang/String;)V",
                    &[JValue::Object(&text)],
                )?;
            }
            None => {
                env.call_method(app, method, "()V", &[])?;
            }
        }
        Ok(())
    })
}

/// Plays a haptic through the Activity's view: see `sheet::Haptic::code`.
pub fn haptic(kind: i32) -> anyhow::Result<()> {
    activity(|env, app| {
        env.call_method(app, "haptic", "(I)V", &[JValue::Int(kind)])?;
        Ok(())
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_build_mycelium_datalith_DatalithActivity_openLink(
    mut env: JNIEnv<'_>,
    _: JClass<'_>,
    url: JString<'_>,
) {
    if let Ok(url) = env.get_string(&url) {
        crate::commands::link(url.into());
    }
}
#[unsafe(no_mangle)]
extern "system" fn Java_build_mycelium_datalith_DatalithActivity_themePicked(
    mut env: JNIEnv<'_>,
    _: JClass<'_>,
    json: JString<'_>,
    error: JString<'_>,
) {
    let result = (|| {
        if error.is_null() {
            Ok(env.get_string(&json)?.into())
        } else {
            anyhow::bail!("{}", env.get_string(&error)?.to_string_lossy())
        }
    })();
    crate::commands::theme_picked(result);
}

/// Something was done with the sheet on screen: see `sheet::Event::parse`.
#[unsafe(no_mangle)]
extern "system" fn Java_build_mycelium_datalith_DatalithActivity_sheetEvent(
    mut env: JNIEnv<'_>,
    _: JClass<'_>,
    id: i64,
    kind: JString<'_>,
    index: i32,
    text: JString<'_>,
) {
    let Ok(kind) = env.get_string(&kind).map(String::from) else {
        return;
    };
    let text = if text.is_null() {
        String::new()
    } else {
        env.get_string(&text)
            .map_or_else(|_| String::new(), String::from)
    };
    crate::commands::sheet_event(u64::try_from(id).unwrap_or_default(), &kind, index, text);
}
/// The toast's action was tapped.
#[unsafe(no_mangle)]
extern "system" fn Java_build_mycelium_datalith_DatalithActivity_toastAction(
    _: JNIEnv<'_>,
    _: JClass<'_>,
    id: i64,
) {
    crate::commands::toast_action(u64::try_from(id).unwrap_or_default());
}
/// Whether animations are off: the Activity reports it when it starts and
/// whenever the setting changes.
#[unsafe(no_mangle)]
extern "system" fn Java_build_mycelium_datalith_DatalithActivity_motionChanged(
    _: JNIEnv<'_>,
    _: JClass<'_>,
    reduce: jni::sys::jboolean,
) {
    crate::commands::reduce_motion(reduce != 0);
}
/// The font size setting changed while the app runs: the Activity handles the
/// configuration change itself, so nothing else tells the app.
#[unsafe(no_mangle)]
extern "system" fn Java_build_mycelium_datalith_DatalithActivity_textSizeChanged(
    _: JNIEnv<'_>,
    _: JClass<'_>,
) {
    crate::commands::text_size_changed();
}

/// Whether the folder of `grant` can still be opened: the grant is still
/// held and the folder still there. It asks the provider: call it away from
/// the main thread.
pub fn available(grant: &str) -> bool {
    Provider(grant.into())
        .is_directory(Path::new(""))
        .unwrap_or(false)
}

/// Whether the system confirms a copy to the clipboard itself: Android 13
/// (API 33) and later show their own preview of what was copied.
pub fn system_confirms_copy() -> bool {
    /// `Build.VERSION_CODES.TIRAMISU`.
    const TIRAMISU: i32 = 33;
    static API: std::sync::OnceLock<i32> = std::sync::OnceLock::new();
    *API.get_or_init(|| {
        activity(|env, _| {
            Ok(env
                .get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?
                .i()?)
        })
        .unwrap_or(0)
    }) >= TIRAMISU
}

pub fn share_cache() -> anyhow::Result<PathBuf> {
    activity(|env, app| {
        let dir = env
            .call_method(app, "getCacheDir", "()Ljava/io/File;", &[])?
            .l()?;
        let path = JString::from(
            env.call_method(dir, "getAbsolutePath", "()Ljava/lang/String;", &[])?
                .l()?,
        );
        Ok(PathBuf::from(String::from(env.get_string(&path)?)))
    })
}

pub fn share_file(file: &Path, image: bool) -> anyhow::Result<()> {
    activity(|env, app| {
        let path = env.new_string(file.to_string_lossy())?;
        env.call_method(
            app,
            "shareDocument",
            "(Ljava/lang/String;Z)V",
            &[JValue::Object(&path), JValue::Bool(u8::from(image))],
        )?;
        Ok(())
    })
}

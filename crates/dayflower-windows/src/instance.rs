// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! One running copy, as the C# app's `Program.RedirectToRunningInstance` keeps it with the Windows App SDK's
//! `AppInstance`: a second launch (Start menu, the Run entry at sign-in, a notification click) hands its launch to the
//! running copy, which shows itself unless the launch was at sign-in, and exits.
//!
//! The SDK's instances are told apart by the program's path, lowercased, in the user's session; so are these, so the
//! real install, a test install and a development build never hand over to one another. The running copy owns a
//! named mutex for as long as it runs (one that ended without letting go leaves it abandoned, which counts as free)
//! and listens on a hidden message-only window; a second copy finds that window and sends it `WM_COPYDATA`.

use std::path::Path;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use dayflower_services::platform::NotificationAction;
use serde_json::{Value, json};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_TIMEOUT, GetLastError, HANDLE, HWND, LPARAM, LRESULT, SetLastError,
    WAIT_ABANDONED, WAIT_OBJECT_0, WIN32_ERROR, WPARAM,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DispatchMessageW, FindWindowExW,
    GWLP_USERDATA, GetMessageW, GetWindowLongPtrW, GetWindowThreadProcessId, HWND_MESSAGE, MSG,
    PostMessageW, PostQuitMessage, RegisterClassW, SMTO_ABORTIFHUNG, SendMessageTimeoutW,
    SetWindowLongPtrW, UnregisterClassW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_COPYDATA,
    WM_DESTROY, WNDCLASSW,
};
use windows::core::{HSTRING, PCWSTR};

use crate::inbox::Inbox;

/// Marks a `WM_COPYDATA` as a launch handed over by another copy.
const HANDOVER: usize = 0x4446_4C57;

/// How long a second copy keeps trying to reach the running one, which may be starting or closing.
const ANSWER_WAIT: Duration = Duration::from_secs(5);

/// A launch handed over by a second copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Activation {
    /// Started from Start or by the Run entry: its command-line arguments (without the program), where
    /// [`crate::startup::BACKGROUND_ARGUMENT`] means at sign-in, when the window stays hidden.
    Launch(Vec<String>),
    /// A notification click that reached the second copy.
    Click(NotificationAction),
}

/// What became of this launch.
pub enum Start {
    /// This is the running copy now.
    Main(MainCopy),
    /// The running copy has the launch; this one exits.
    HandedOver,
    /// Another copy holds on but didn't answer in 5 seconds; this one exits rather than run as a second copy.
    NoAnswer,
}

/// The running copy: it owns the lock and listens for launches handed over.
pub struct MainCopy {
    lock: HANDLE,
    window: Option<(HWND, JoinHandle<()>)>,
    /// Why there's no window to listen on, when there isn't.
    not_listening: Option<String>,
    inbox: Arc<Inbox<Activation>>,
}

// SAFETY: the lock's handle and the window's handle are only closed or posted to, which Windows allows from any
// thread.
unsafe impl Send for MainCopy {}

impl MainCopy {
    /// Starts passing launches handed over to `deliver`, including any that came before. `deliver` runs on the
    /// listening window's thread while a lock is held, one launch at a time, while the second copy waits: it must
    /// return quickly (hand the launch to the app's own thread), must not call back into this `MainCopy`, and must
    /// not panic.
    pub fn deliver_activations_to(&self, deliver: impl Fn(Activation) + Send + 'static) {
        self.inbox.deliver_to(deliver);
    }

    /// Why this copy can't be reached by a second one (it has no listening window), or `None` when it can. It's
    /// logged too.
    pub fn not_listening(&self) -> Option<&str> {
        self.not_listening.as_deref()
    }
}

impl Drop for MainCopy {
    fn drop(&mut self) {
        if let Some((window, thread)) = self.window.take() {
            // SAFETY: the window made by the thread; it closes and the thread's message loop ends.
            let _ = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            let _ = thread.join();
        }
        // SAFETY: the lock opened in `claim`, closed once; it's let go when its thread ends.
        let _ = unsafe { CloseHandle(self.lock) };
    }
}

/// Becomes the running copy, or hands this launch over to it: C#'s `RedirectToRunningInstance`. Call it on the
/// thread that runs the app's window (it owns the lock for as long as it lives), after registering for notification
/// clicks. `activations` is asked once, only when another copy runs: this launch's arguments, or the click that
/// started it, and any clicks that came meanwhile. When this copy becomes the running one while it tries (the other
/// quit meanwhile), what it took arrives through [`MainCopy::deliver_activations_to`] instead (so
/// `Notifications::launch_click` has nothing left).
///
/// # Errors
///
/// Windows' reason when the lock can't be made.
pub fn start(activations: impl FnOnce() -> Vec<Activation>) -> windows::core::Result<Start> {
    start_as(
        &key(&std::env::current_exe()?),
        activations,
        ANSWER_WAIT,
        ANSWER_WAIT,
    )
}

/// `longest_send`: the most one send may take ([`ANSWER_WAIT`] in the app; shorter in tests).
fn start_as(
    key: &str,
    activations: impl FnOnce() -> Vec<Activation>,
    wait: Duration,
    longest_send: Duration,
) -> windows::core::Result<Start> {
    let deadline = Instant::now() + wait;
    let mut activations = Some(activations);
    let mut handed: Option<Vec<Activation>> = None;
    loop {
        if let Some(main) = claim(key)? {
            // Became the running copy while trying to hand over (the other one quit): what was taken for the
            // handover is this copy's own launch now.
            for activation in handed.into_iter().flatten() {
                main.inbox.push(activation);
            }
            return Ok(Start::Main(main));
        }
        let to_send =
            handed.get_or_insert_with(|| activations.take().map(|f| f()).unwrap_or_default());
        let left = deadline.saturating_duration_since(Instant::now());
        match send(key, to_send, left.min(longest_send)) {
            Sent::Taken => return Ok(Start::HandedOver),
            // The running copy may still take a message whose send timed out (it was reading it), so a timed-out
            // send is final: sending again could deliver the launch twice.
            Sent::TimedOut => return Ok(Start::NoAnswer),
            Sent::Not => {}
        }
        if Instant::now() >= deadline {
            return Ok(Start::NoAnswer);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The name both copies use: the program's path lowercased, hashed, as the SDK's `ComputeAppId` tells instances apart.
/// The hash is written out (FNV-1a, 64 bits, over the path's UTF-16 units as little-endian bytes), so every version of
/// the app gives the same name.
fn key(exe: &Path) -> String {
    let hash = exe
        .to_string_lossy()
        .to_lowercase()
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        });
    format!("Dayflower-{hash:016x}")
}

/// The lock, when no other copy holds it; then the listening window too.
fn claim(key: &str) -> windows::core::Result<Option<MainCopy>> {
    // SAFETY: a name that outlives the call; the handle is kept or closed below.
    let lock = unsafe { CreateMutexW(None, false, &HSTRING::from(format!(r"Local\{key}"))) }?;
    // SAFETY: an open handle; not waiting at all.
    let got = unsafe { WaitForSingleObject(lock, 0) };
    if got != WAIT_OBJECT_0 && got != WAIT_ABANDONED {
        // SAFETY: the handle opened above, closed once.
        let _ = unsafe { CloseHandle(lock) };
        return Ok(None);
    }
    let inbox = Arc::new(Inbox::new());
    let (window, not_listening) = match listen(key, Arc::clone(&inbox)) {
        Ok(window) => (Some(window), None),
        Err(reason) => {
            tracing::warn!(%reason, "a second start can't reach this copy: no window to listen on");
            (None, Some(reason))
        }
    };
    Ok(Some(MainCopy {
        lock,
        window,
        not_listening,
        inbox,
    }))
}

/// What became of a send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sent {
    /// The running copy took the launches.
    Taken,
    /// The running copy didn't answer in time; it may still take them.
    TimedOut,
    /// No window, or the message was refused: nothing was taken.
    Not,
}

#[cfg(test)]
thread_local! {
    /// How many sends this thread made, for tests.
    static SENDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Sends the launches to the running copy's window in one message, so it takes all or none of them.
fn send(key: &str, activations: &[Activation], wait: Duration) -> Sent {
    send_bytes(key, &encode(activations), wait)
}

/// As [`send`], with the message's bytes given; `wait` is how long the running copy may take (at least 1 ms).
fn send_bytes(key: &str, bytes: &[u8], wait: Duration) -> Sent {
    let class = HSTRING::from(key);
    // SAFETY: a class name that outlives the call; message-only windows are searched.
    let Ok(window) = (unsafe { FindWindowExW(Some(HWND_MESSAGE), None, &class, PCWSTR::null()) })
    else {
        return Sent::Not;
    };
    let mut process = 0u32;
    // SAFETY: a window handle Windows gave; it writes the process ID.
    unsafe { GetWindowThreadProcessId(window, Some(&raw mut process)) };
    // Let the running copy bring its window to the front.
    // SAFETY: a process ID; failing changes nothing.
    let _ = unsafe { AllowSetForegroundWindow(process) };
    let data = COPYDATASTRUCT {
        dwData: HANDOVER,
        cbData: u32::try_from(bytes.len()).unwrap_or(u32::MAX),
        lpData: bytes.as_ptr().cast_mut().cast(),
    };
    let mut answer = 0usize;
    #[cfg(test)]
    SENDS.with(|sends| sends.set(sends.get() + 1));
    // SAFETY: no arguments; clears the error the call below may set.
    unsafe { SetLastError(WIN32_ERROR(0)) };
    // SAFETY: the data outlives the call, which waits for the running copy to read it, or for `wait`.
    let sent = unsafe {
        SendMessageTimeoutW(
            window,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM((&raw const data) as isize),
            SMTO_ABORTIFHUNG,
            u32::try_from(wait.as_millis()).unwrap_or(u32::MAX).max(1),
            Some(&raw mut answer),
        )
    };
    if sent.0 != 0 {
        if answer == 1 { Sent::Taken } else { Sent::Not }
    // SAFETY: no arguments; the error the call above set.
    } else if unsafe { GetLastError() } == ERROR_TIMEOUT {
        Sent::TimedOut
    } else {
        Sent::Not
    }
}

/// The running copy's hidden window, on a thread of its own.
fn listen(key: &str, inbox: Arc<Inbox<Activation>>) -> Result<(HWND, JoinHandle<()>), String> {
    let class = HSTRING::from(key);
    let (ready, made) = std::sync::mpsc::channel();
    let thread = std::thread::Builder::new()
        .name("launches handed over".to_owned())
        .spawn(move || {
            // SAFETY: this program's own module.
            let instance = unsafe { GetModuleHandleW(PCWSTR::null()) }
                .unwrap_or_default()
                .into();
            let description = WNDCLASSW {
                lpfnWndProc: Some(receive),
                hInstance: instance,
                lpszClassName: PCWSTR(class.as_ptr()),
                ..Default::default()
            };
            // SAFETY: a class description whose name outlives the class (it's unregistered below).
            if unsafe { RegisterClassW(&raw const description) } == 0 {
                let _ = ready.send(Err(windows::core::Error::from_thread().message()));
                return;
            }
            // SAFETY: the class registered above, as a message-only window.
            let window = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    &class,
                    PCWSTR::null(),
                    WINDOW_STYLE(0),
                    0,
                    0,
                    0,
                    0,
                    Some(HWND_MESSAGE),
                    None,
                    Some(instance),
                    None,
                )
            };
            match window {
                Ok(window) => {
                    // The window reads the inbox through this pointer, which the Arc keeps alive until the loop ends.
                    // SAFETY: a window this thread made.
                    unsafe {
                        SetWindowLongPtrW(window, GWLP_USERDATA, Arc::as_ptr(&inbox) as isize)
                    };
                    let _ = ready.send(Ok(SendHwnd(window)));
                    let mut message = MSG::default();
                    // SAFETY: this thread's own messages, until WM_QUIT.
                    while unsafe { GetMessageW(&raw mut message, None, 0, 0) }.as_bool() {
                        // SAFETY: a message GetMessageW filled.
                        unsafe { DispatchMessageW(&raw const message) };
                    }
                }
                Err(e) => {
                    let _ = ready.send(Err(e.message()));
                }
            }
            // SAFETY: the class registered above, no window of it left.
            let _ = unsafe { UnregisterClassW(&class, Some(instance)) };
            drop(inbox);
        })
        .map_err(|e| e.to_string())?;
    match made.recv() {
        Ok(Ok(SendHwnd(window))) => Ok((window, thread)),
        Ok(Err(reason)) => Err(reason),
        Err(_) => Err("The window for launches handed over stopped".to_owned()),
    }
}

/// A window handle passed from the thread that made it.
struct SendHwnd(HWND);

// SAFETY: a window handle is a number any thread may post to.
unsafe impl Send for SendHwnd {}

extern "system" fn receive(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_COPYDATA => {
            // SAFETY: Windows passes a COPYDATASTRUCT, valid for this call, with `cbData` bytes at `lpData`.
            let data = unsafe { &*(lparam.0 as *const COPYDATASTRUCT) };
            // SAFETY: the window's own data: the inbox pointer set when it was made (null before that).
            let inbox =
                unsafe { GetWindowLongPtrW(window, GWLP_USERDATA) } as *const Inbox<Activation>;
            if data.dwData != HANDOVER || inbox.is_null() || data.lpData.is_null() {
                return LRESULT(0);
            }
            // SAFETY: as above.
            let bytes = unsafe {
                std::slice::from_raw_parts(data.lpData.cast::<u8>(), data.cbData as usize)
            };
            match decode(bytes) {
                Some(activations) => {
                    for activation in activations {
                        // SAFETY: the Arc the window's thread holds keeps the inbox alive while it handles messages.
                        unsafe { &*inbox }.push(activation);
                    }
                    LRESULT(1)
                }
                None => LRESULT(0),
            }
        }
        WM_DESTROY => {
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // SAFETY: Windows' default handling, with what it passed.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

/// The launches as one JSON list.
fn encode(activations: &[Activation]) -> Vec<u8> {
    let list: Vec<Value> = activations
        .iter()
        .map(|activation| match activation {
            Activation::Launch(arguments) => json!({ "launch": arguments }),
            Activation::Click(click) => json!({ "click": {
                "action": click.action,
                "id": click.id,
                "snooze": click.snooze_choice,
                "response": click.response,
            }}),
        })
        .collect();
    Value::Array(list).to_string().into_bytes()
}

/// What another copy sent: every launch in the list, or `None` when any of it isn't one.
fn decode(bytes: &[u8]) -> Option<Vec<Activation>> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    value.as_array()?.iter().map(decode_one).collect()
}

fn decode_one(value: &Value) -> Option<Activation> {
    if let Some(arguments) = value.get("launch") {
        let arguments = arguments
            .as_array()?
            .iter()
            .map(|a| a.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()?;
        return Some(Activation::Launch(arguments));
    }
    let click = value.get("click")?;
    let text = |field: &str| click.get(field).and_then(Value::as_str).map(str::to_owned);
    Some(Activation::Click(NotificationAction {
        action: text("action")?,
        id: text("id"),
        snooze_choice: text("snooze"),
        response: text("response"),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::mpsc;

    fn test_key() -> String {
        key(Path::new(&format!(
            r"C:\Tests\{:?}\Dayflower.exe",
            windows::core::GUID::new().unwrap()
        )))
    }

    fn click() -> NotificationAction {
        NotificationAction {
            action: "snooze".to_owned(),
            id: Some("0123456789ABCDEF".to_owned()),
            snooze_choice: Some("5".to_owned()),
            response: None,
        }
    }

    #[test]
    fn copies_are_told_apart_by_their_programs_path() {
        let real = key(Path::new(r"C:\Apps\Dayflower\current\Dayflower.exe"));
        assert_eq!(
            real,
            key(Path::new(r"c:\apps\dayflower\CURRENT\Dayflower.EXE"))
        );
        assert_ne!(
            real,
            key(Path::new(r"C:\Apps\DayflowerTest\current\Dayflower.exe"))
        );
        assert!(real.starts_with("Dayflower-") && real.len() == "Dayflower-".len() + 16);
    }

    #[test]
    fn launches_survive_the_trip() {
        let launches = vec![
            Activation::Launch(vec!["--background".to_owned(), "zespół \"x\"".to_owned()]),
            Activation::Launch(Vec::new()),
            Activation::Click(click()),
            Activation::Click(NotificationAction {
                action: "open".to_owned(),
                id: None,
                snooze_choice: None,
                response: Some("accepted".to_owned()),
            }),
        ];
        assert_eq!(decode(&encode(&launches)), Some(launches));
        assert_eq!(decode(&encode(&[])), Some(Vec::new()));
        assert_eq!(decode(b"not json"), None);
        assert_eq!(decode(br#"{"launch": []}"#), None, "one launch, not a list");
        assert_eq!(decode(br#"[{"launch": [1]}]"#), None);
        // One that isn't a launch spoils the whole list.
        assert_eq!(decode(br#"[{"launch": []}, {"click": {"id": "x"}}]"#), None);
    }

    #[test]
    fn the_name_is_the_same_in_every_version() {
        // FNV-1a 64 over "c:\apps\dayflower\current\dayflower.exe" in UTF-16, worked out apart from this code.
        assert_eq!(
            key(Path::new(r"C:\Apps\Dayflower\current\Dayflower.exe")),
            "Dayflower-80550c87d3599d89"
        );
    }

    /// Runs `start_as` on a thread of its own (each copy owns the lock from its own thread), keeping the thread
    /// alive until told to end, so its lock isn't abandoned.
    fn copy_on_thread(
        key: String,
        activations: Vec<Activation>,
        wait: Duration,
    ) -> (
        mpsc::Receiver<&'static str>,
        mpsc::Sender<()>,
        JoinHandle<Option<MainCopy>>,
    ) {
        let (result, outcome) = mpsc::channel();
        let (end, ended) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            let start = start_as(&key, || activations, wait, ANSWER_WAIT).unwrap();
            let (name, main) = match start {
                Start::Main(main) => ("main", Some(main)),
                Start::HandedOver => ("handed over", None),
                Start::NoAnswer => ("no answer", None),
            };
            result.send(name).unwrap();
            let _ = ended.recv();
            main
        });
        (outcome, end, thread)
    }

    #[test]
    fn a_second_launch_is_handed_to_the_running_copy() {
        let key = test_key();
        let (first, end_first, first_thread) =
            copy_on_thread(key.clone(), Vec::new(), Duration::ZERO);
        assert_eq!(first.recv().unwrap(), "main");
        let got = Arc::new(Mutex::new(Vec::new()));
        // The running copy is ready only now; what came before waits.
        let launches = vec![
            Activation::Launch(vec!["--background".to_owned()]),
            Activation::Click(click()),
        ];
        let (second, end_second, second_thread) =
            copy_on_thread(key.clone(), launches.clone(), Duration::from_secs(5));
        assert_eq!(second.recv().unwrap(), "handed over");
        end_second.send(()).unwrap();
        assert!(second_thread.join().unwrap().is_none());

        end_first.send(()).unwrap();
        let main = first_thread.join().unwrap().expect("the running copy");
        let sink = Arc::clone(&got);
        main.deliver_activations_to(move |activation| sink.lock().unwrap().push(activation));
        assert_eq!(*got.lock().unwrap(), launches);
        drop(main);
    }

    #[test]
    fn a_copy_that_ended_without_letting_go_leaves_the_lock_free() {
        let key = test_key();
        let (first, end_first, first_thread) =
            copy_on_thread(key.clone(), Vec::new(), Duration::ZERO);
        assert_eq!(first.recv().unwrap(), "main");
        end_first.send(()).unwrap();
        // Its thread has ended while it still has the lock (as when a copy crashes): the lock is abandoned.
        let main = first_thread.join().unwrap();
        let (next, end_next, next_thread) = copy_on_thread(key, Vec::new(), Duration::ZERO);
        assert_eq!(next.recv().unwrap(), "main");
        end_next.send(()).unwrap();
        drop(next_thread.join().unwrap());
        drop(main);
    }

    #[test]
    fn a_copy_that_doesnt_answer_is_given_up_on() {
        let key = test_key();
        // Another copy holds the lock but has no window yet (it's starting, say).
        let (release, holder) = hold_lock(&key);
        let asked = Arc::new(Mutex::new(0));
        let count = Arc::clone(&asked);
        let start = Instant::now();
        let outcome = start_as(
            &key,
            move || {
                *count.lock().unwrap() += 1;
                vec![Activation::Launch(Vec::new())]
            },
            Duration::from_millis(300),
            ANSWER_WAIT,
        )
        .unwrap();
        assert!(matches!(outcome, Start::NoAnswer));
        assert!(start.elapsed() >= Duration::from_millis(300));
        assert_eq!(*asked.lock().unwrap(), 1, "the launch is worked out once");
        release.send(()).unwrap();
        holder.join().unwrap();
    }

    /// A lock held by a thread of its own until `release` is sent, as another copy holds it.
    fn hold_lock(key: &str) -> (mpsc::Sender<()>, JoinHandle<()>) {
        let name = format!(r"Local\{key}");
        let (held, release) = (mpsc::channel(), mpsc::channel::<()>());
        let holder = std::thread::spawn(move || {
            // SAFETY: a name that outlives the call; the handle is closed below.
            let lock = unsafe { CreateMutexW(None, true, &HSTRING::from(name)) }.unwrap();
            held.0.send(()).unwrap();
            let _ = release.1.recv();
            // SAFETY: the handle opened above, closed once.
            let _ = unsafe { CloseHandle(lock) };
        });
        held.1.recv().unwrap();
        (release.0, holder)
    }

    #[test]
    fn a_copy_that_becomes_the_running_one_keeps_its_launches() {
        // The running copy quits while the second one tries to hand over (a toast clicked while Dayflower quits):
        // the second one becomes the running copy, and the click it took is its own launch now. The other copy lets
        // go only once the second has taken its launch, so the order holds however late the second one starts.
        let key = test_key();
        let (release, holder) = hold_lock(&key);
        let copy = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            let started = start_as(
                &key,
                move || {
                    release.send(()).unwrap();
                    vec![Activation::Click(click())]
                },
                Duration::from_secs(5),
                ANSWER_WAIT,
            )
            .unwrap();
            match started {
                Start::Main(main) => main,
                _ => panic!("not the running copy"),
            }
        });
        let main = copy.join().unwrap();
        holder.join().unwrap();
        let got = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&got);
        main.deliver_activations_to(move |activation| sink.lock().unwrap().push(activation));
        assert_eq!(*got.lock().unwrap(), [Activation::Click(click())]);
    }

    #[test]
    fn a_send_that_times_out_ends_at_the_deadline_and_isnt_sent_again() {
        // The running copy is busy (its app takes 1.5 s over each launch): the second copy gives up at its deadline,
        // not after a send of its own length, and its launch arrives at most once.
        let key = test_key();
        let got = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&got);
        let (ready, is_ready) = mpsc::channel();
        let (end, ended) = mpsc::channel::<()>();
        let running_key = key.clone();
        let running = std::thread::spawn(move || {
            let Start::Main(main) =
                start_as(&running_key, Vec::new, Duration::ZERO, ANSWER_WAIT).unwrap()
            else {
                panic!("not the running copy");
            };
            main.deliver_activations_to(move |activation| {
                std::thread::sleep(Duration::from_millis(1500));
                sink.lock().unwrap().push(activation);
            });
            ready.send(()).unwrap();
            let _ = ended.recv();
        });
        is_ready.recv().unwrap();
        let start = Instant::now();
        let launch = Activation::Launch(vec!["B".to_owned()]);
        let to_send = launch.clone();
        let outcome = start_as(
            &key,
            move || vec![to_send],
            Duration::from_millis(300),
            ANSWER_WAIT,
        )
        .unwrap();
        assert!(matches!(outcome, Start::NoAnswer));
        assert!(
            start.elapsed() < Duration::from_millis(1200),
            "{:?}",
            start.elapsed()
        );
        std::thread::sleep(Duration::from_millis(2500));
        // Windows drops a message whose send timed out before the copy picked it up; one it was handling arrives. Either
        // way, never twice.
        let got = got.lock().unwrap();
        assert!(
            got.len() <= 1 && got.iter().all(|a| *a == launch),
            "{got:?}"
        );
        end.send(()).unwrap();
        running.join().unwrap();
    }

    #[test]
    fn a_handover_is_taken_whole_or_not_at_all() {
        let key = test_key();
        let (first, end_first, first_thread) =
            copy_on_thread(key.clone(), Vec::new(), Duration::ZERO);
        assert_eq!(first.recv().unwrap(), "main");
        // A list whose second item isn't a launch: refused, and nothing of it is delivered.
        assert_eq!(
            Sent::Not,
            send_bytes(
                &key,
                br#"[{"launch": ["--background"]}, {"click": {"id": "x"}}]"#,
                ANSWER_WAIT
            )
        );
        // Then a whole one, delivered once.
        let launches = vec![Activation::Launch(Vec::new()), Activation::Click(click())];
        assert_eq!(send(&key, &launches, ANSWER_WAIT), Sent::Taken);
        end_first.send(()).unwrap();
        let main = first_thread.join().unwrap().expect("the running copy");
        let got = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&got);
        main.deliver_activations_to(move |activation| sink.lock().unwrap().push(activation));
        assert_eq!(*got.lock().unwrap(), launches);
    }

    #[test]
    fn a_running_copy_without_its_window_says_why() {
        let key = test_key();
        // The window's class is taken already, so the listening window can't be made.
        let class = HSTRING::from(key.as_str());
        // SAFETY: this program's own module.
        let instance = unsafe { GetModuleHandleW(PCWSTR::null()) }.unwrap().into();
        let description = WNDCLASSW {
            lpfnWndProc: Some(receive),
            hInstance: instance,
            lpszClassName: PCWSTR(class.as_ptr()),
            ..Default::default()
        };
        // SAFETY: a class description whose name outlives the class, unregistered below.
        assert_ne!(unsafe { RegisterClassW(&raw const description) }, 0);
        let (outcome, end, thread) = copy_on_thread(key, Vec::new(), Duration::ZERO);
        assert_eq!(outcome.recv().unwrap(), "main");
        end.send(()).unwrap();
        let main = thread.join().unwrap().expect("the running copy");
        assert!(main.not_listening().is_some());
        drop(main);
        // SAFETY: the class registered above.
        unsafe { UnregisterClassW(&class, Some(instance)) }.unwrap();
    }

    #[test]
    fn a_send_that_timed_out_is_final() {
        // The running copy's app takes 500 ms over each launch. A 50 ms send reports the timeout; the copy still
        // takes that message (it was reading it). A second copy whose sends time out the same way ends at its first
        // one, though its deadline is far off, so nothing it sent can arrive twice.
        let key = test_key();
        let got = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&got);
        let (ready, is_ready) = mpsc::channel();
        let (end, ended) = mpsc::channel::<()>();
        let running_key = key.clone();
        let running = std::thread::spawn(move || {
            let Start::Main(main) =
                start_as(&running_key, Vec::new, Duration::ZERO, ANSWER_WAIT).unwrap()
            else {
                panic!("not the running copy");
            };
            main.deliver_activations_to(move |activation| {
                std::thread::sleep(Duration::from_millis(500));
                sink.lock().unwrap().push(activation);
            });
            ready.send(()).unwrap();
            let _ = ended.recv();
        });
        is_ready.recv().unwrap();
        let first = Activation::Launch(vec!["A".to_owned()]);
        assert_eq!(
            send(
                &key,
                std::slice::from_ref(&first),
                Duration::from_millis(50)
            ),
            Sent::TimedOut
        );
        let before = SENDS.with(std::cell::Cell::get);
        let second = Activation::Launch(vec!["B".to_owned()]);
        let to_send = second.clone();
        let outcome = start_as(
            &key,
            move || vec![to_send],
            Duration::from_secs(3),
            Duration::from_millis(50),
        )
        .unwrap();
        assert!(matches!(outcome, Start::NoAnswer));
        assert_eq!(SENDS.with(std::cell::Cell::get) - before, 1, "sent once");
        std::thread::sleep(Duration::from_millis(1500));
        let got = got.lock().unwrap().clone();
        assert_eq!(got.iter().filter(|a| **a == first).count(), 1, "{got:?}");
        assert!(got.iter().filter(|a| **a == second).count() <= 1, "{got:?}");
        end.send(()).unwrap();
        running.join().unwrap();
    }
}

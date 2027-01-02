//! Lets a model see the screen and use the mouse and the keyboard. As long as it does, a golden
//! border is on the screen, with a button that stops it. See docs/computers.md.

#![allow(
    clippy::significant_drop_tightening,
    reason = "the lock of a session is held until nothing is left on the screen"
)]

mod action;
#[cfg(target_os = "linux")]
mod border;
mod input;
#[cfg(not(target_os = "linux"))]
mod native;
mod place;
mod server;
#[cfg(target_os = "linux")]
mod wayland;
#[cfg(target_os = "linux")]
mod x11;

use std::{
    any::Any,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, bail};
use image::{RgbImage, codecs::jpeg::JpegEncoder, imageops};
use tokio::{
    sync::{Mutex as AsyncMutex, oneshot},
    time::sleep,
};
use tokio_util::sync::CancellationToken;

use self::action::{Action, Button, Key, Kind, Point};
pub use self::{
    place::{Allowed, Computer, check},
    server::start,
};

const fn pause_of(real: u64) -> Duration {
    Duration::from_millis(if cfg!(test) { 1 } else { real })
}

/// Until the window is gone and the border is there.
const BEGIN: Duration = pause_of(600);
/// The system can need longer to show the border.
const BORDER: Duration = Duration::from_millis(if cfg!(test) { 100 } else { 5000 });
/// Of the border, as in the page, but a little lighter than its buttons.
const GOLD: [u8; 3] = [0xe0, 0x9b, 0x1a];
/// Until the screen shows what an action has done.
const SETTLE: Duration = pause_of(700);
const WAIT: Duration = pause_of(3000);
/// Programs can miss what is faster.
const CLICK: Duration = pause_of(40);
const LETTER: Duration = pause_of(8);
const DRAG_STEPS: u32 = 20;
/// Without a call for so long, the model is not in control any more.
const IDLE: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 300_000 });
/// The longest side of a screenshot. Some models do not take more.
const MAX_SIDE: u32 = 1540;
const QUALITY: u8 = 85;

const STOPPED: &str = "The user has stopped you from using the computer. Do not call this tool \
                       again. Tell the user what you have done so far, and ask how to go on.";

/// A part of all screens together, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// One screen, and the mouse and keyboard. Stays in one thread.
trait Desktop {
    /// Where the border belongs. None if that is not known.
    fn area(&self) -> Option<Area>;
    fn screenshot(&mut self) -> Result<RgbImage>;
    fn move_to(&mut self, to: Point) -> Result<()>;
    fn button(&mut self, button: Button, is_down: bool) -> Result<()>;
    /// In steps of the wheel, to the right and down.
    fn scroll(&mut self, x: i32, y: i32) -> Result<()>;
    fn key(&mut self, key: Key, is_down: bool) -> Result<()>;
    fn letter(&mut self, letter: char) -> Result<()>;
    /// Inserts a line with letters that the keyboard may lack. None if `letter` can do them all.
    fn paste(&mut self, _line: &str) -> Option<Result<()>> {
        None
    }
}

/// Ends the control as if the user had pressed the button.
type Stop = Arc<dyn Fn() + Send + Sync>;

/// What is around the model: the system and the app.
trait Place: Send + Sync {
    /// Can take as long as the user needs to allow it.
    fn open(&self, abort: &CancellationToken, stop: &Stop) -> Result<Box<dyn Desktop>>;
    /// The border disappears with what this returns.
    fn show_border(&self, area: Option<Area>, stop: &Stop) -> Result<Box<dyn Any>>;
    /// Takes the window of the app away, so that the model cannot click in it. Returns whether it
    /// was there.
    fn hide_window(&self) -> bool;
    fn show_window(&self);
}

/// An action, and where the screenshot after it goes.
type Job = (Action, oneshot::Sender<Result<Vec<u8>>>);

struct Session {
    jobs: mpsc::Sender<Job>,
    /// Ends when nothing is left on the screen.
    ended: oneshot::Receiver<()>,
    /// Ends what is being done.
    abort: CancellationToken,
    last: Instant,
}

pub struct Control {
    place: Arc<dyn Place>,
    /// Held during an action, so that there is only one at a time.
    session: AsyncMutex<Option<Session>>,
    /// Of the last session.
    abort: Mutex<CancellationToken>,
    /// The user does not want it until the answer is over.
    is_stopped: AtomicBool,
    is_active: AtomicBool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Control {
    fn new(place: Arc<dyn Place>) -> Arc<Self> {
        Arc::new(Self {
            place,
            session: AsyncMutex::default(),
            abort: Mutex::default(),
            is_stopped: AtomicBool::new(false),
            is_active: AtomicBool::new(false),
        })
    }

    pub fn of(computer: Computer) -> Arc<Self> {
        Self::new(Arc::new(computer))
    }

    /// Whether a model is in control. Then, whoever clicks is perhaps not the user.
    pub fn is_active(&self) -> bool {
        self.is_active.load(Ordering::SeqCst)
    }

    /// Does an action and returns the screen after it as JPEG. An error is for the model.
    async fn run(
        self: &Arc<Self>,
        action: Action,
        cancelled: CancellationToken,
    ) -> Result<Vec<u8>, String> {
        let mut session = self.session.lock().await;
        if session.is_none() {
            let begun = self.begin(&cancelled).await;
            *session = Some(begun.map_err(|error| {
                if self.is_stopped.load(Ordering::SeqCst) {
                    return STOPPED.to_owned();
                }
                format!("The computer cannot be controlled: {error:#}")
            })?);
        }
        let Some(Session { jobs, abort, .. }) = session.as_ref() else {
            return Err(STOPPED.to_owned());
        };
        let (answer, answered) = oneshot::channel();
        let _ = jobs.send((action, answer));
        let abort = abort.clone();
        tokio::pin!(answered);
        let done = tokio::select! {
            done = &mut answered => done,
            () = cancelled.cancelled() => {
                abort.cancel();
                answered.await
            }
        };
        if abort.is_cancelled() {
            self.end(&mut session).await;
            return Err(STOPPED.to_owned());
        }
        if let Some(session) = session.as_mut() {
            session.last = Instant::now();
        }
        match done {
            Ok(Ok(picture)) => Ok(picture),
            Ok(Err(error)) => Err(format!("This did not work: {error:#}")),
            Err(_) => {
                self.end(&mut session).await;
                Err("The control of the computer has broken off.".to_owned())
            }
        }
    }

    async fn begin(self: &Arc<Self>, cancelled: &CancellationToken) -> Result<Session> {
        let abort = CancellationToken::new();
        *lock(&self.abort) = abort.clone();
        // After that, `stop` finds the right one to cancel.
        if self.is_stopped.load(Ordering::SeqCst) {
            bail!("the user has stopped it");
        }
        self.is_active.store(true, Ordering::SeqCst);
        let (jobs, to_do) = mpsc::channel();
        let (ready, is_ready) = oneshot::channel();
        let (end, ended) = oneshot::channel();
        let (place, stop, token) = (Arc::clone(&self.place), self.stopper(), abort.clone());
        thread::spawn(move || {
            work(&*place, &token, &stop, &to_do, ready);
            place.show_window();
            let _ = end.send(());
        });
        let is_ready = async { is_ready.await.context("it broke off")? };
        let begun = tokio::select! {
            begun = is_ready => begun,
            () = cancelled.cancelled() => {
                abort.cancel();
                Err(anyhow::anyhow!("it was cancelled"))
            }
        };
        if let Err(error) = begun {
            drop(jobs);
            let _ = ended.await;
            self.is_active.store(false, Ordering::SeqCst);
            return Err(error);
        }
        tauri::async_runtime::spawn(Arc::clone(self).watch(abort.clone()));
        Ok(Session {
            jobs,
            ended,
            abort,
            last: Instant::now(),
        })
    }

    /// Ends a session that the model has forgotten.
    async fn watch(self: Arc<Self>, abort: CancellationToken) {
        let mut wait = IDLE;
        loop {
            tokio::select! {
                () = abort.cancelled() => return,
                () = sleep(wait) => {}
            }
            let mut session = self.session.lock().await;
            let Some(current) = session.as_ref() else {
                return;
            };
            if abort.is_cancelled() {
                return;
            }
            wait = IDLE.saturating_sub(current.last.elapsed());
            if wait.is_zero() {
                self.end(&mut session).await;
                return;
            }
        }
    }

    /// Returns when nothing is left on the screen.
    async fn end(&self, session: &mut Option<Session>) {
        if let Some(Session {
            jobs, ended, abort, ..
        }) = session.take()
        {
            abort.cancel();
            drop(jobs);
            let _ = ended.await;
            self.is_active.store(false, Ordering::SeqCst);
        }
    }

    /// The user takes the control back. The model does not get it again during this answer.
    pub async fn stop(&self) {
        // Too late, and the next answer should not suffer from it.
        if !self.is_active() {
            return;
        }
        self.is_stopped.store(true, Ordering::SeqCst);
        lock(&self.abort).cancel();
        let mut session = self.session.lock().await;
        self.end(&mut session).await;
    }

    fn stopper(self: &Arc<Self>) -> Stop {
        let control = Arc::downgrade(self);
        Arc::new(move || {
            if let Some(control) = control.upgrade() {
                tauri::async_runtime::spawn(async move { control.stop().await });
            }
        })
    }

    /// The answer is over, or nobody is there any more who could call something.
    async fn finish(&self) {
        lock(&self.abort).cancel();
        let mut session = self.session.lock().await;
        self.end(&mut session).await;
        self.is_stopped.store(false, Ordering::SeqCst);
    }

    /// Asks the system for what it only gives with the consent of the user, so that it does not ask
    /// in the middle of an answer.
    pub async fn prepare(self: &Arc<Self>) -> Result<()> {
        let session = self.session.lock().await;
        if session.is_some() {
            return Ok(());
        }
        let place = Arc::clone(&self.place);
        let stop: Stop = Arc::new(|| {});
        let opened = tauri::async_runtime::spawn_blocking(move || {
            let mut desktop = place.open(&CancellationToken::new(), &stop)?;
            desktop.screenshot().map(drop)
        });
        let opened = opened.await.context("asking the system")?;
        drop(session);
        opened
    }
}

/// Does all actions of a session, in a thread of its own.
fn work(
    place: &dyn Place,
    abort: &CancellationToken,
    stop: &Stop,
    jobs: &mpsc::Receiver<Job>,
    ready: oneshot::Sender<Result<()>>,
) {
    let set_up = || {
        let mut desktop = place.open(abort, stop)?;
        place.hide_window();
        let border = place.show_border(desktop.area(), stop);
        let border = border.context("the golden border cannot be shown")?;
        pause(BEGIN, abort)?;
        if desktop.area().is_some() {
            find_border(&mut *desktop, abort)?;
        }
        Ok((desktop, border))
    };
    let (mut desktop, border) = match set_up() {
        Ok(all) => all,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    if ready.send(Ok(())).is_err() {
        return;
    }
    while let Ok((action, answer)) = jobs.recv() {
        // The user can have opened it to allow another tool. Nothing may be clicked before it is gone.
        let is_gone = if place.hide_window() {
            pause(BEGIN, abort)
        } else {
            Ok(())
        };
        let _ = answer.send(is_gone.and_then(|()| perform(&mut *desktop, &action, abort)));
    }
    drop(desktop);
    drop(border);
}

/// Waits until the border really is on the screen.
fn find_border(desktop: &mut dyn Desktop, abort: &CancellationToken) -> Result<()> {
    let begin = Instant::now();
    loop {
        let screen = desktop.screenshot()?;
        let pixel = screen.get_pixel_checked(screen.width() / 4, 1);
        let is_gold = pixel.is_some_and(|pixel| {
            let parts = pixel.0.into_iter().zip(GOLD);
            parts.into_iter().all(|(a, b)| a.abs_diff(b) < 32)
        });
        if is_gold {
            return Ok(());
        }
        if begin.elapsed() > BORDER {
            bail!("the golden border does not appear");
        }
        pause(CLICK, abort)?;
    }
}

fn pause(mut time: Duration, abort: &CancellationToken) -> Result<()> {
    const PIECE: Duration = Duration::from_millis(50);
    loop {
        if abort.is_cancelled() {
            bail!("it was stopped");
        }
        if time.is_zero() {
            return Ok(());
        }
        let piece = time.min(PIECE);
        thread::sleep(piece);
        time -= piece;
    }
}

fn perform(
    desktop: &mut dyn Desktop,
    action: &Action,
    abort: &CancellationToken,
) -> Result<Vec<u8>> {
    let mut held = Vec::new();
    let mut done = Ok(());
    for key in &action.keys {
        done = pause(CLICK, abort).and_then(|()| {
            held.push(*key);
            desktop.key(*key, true)
        });
        if done.is_err() {
            break;
        }
    }
    let done = done.and_then(|()| act(desktop, &action.kind, abort));
    // Whatever has happened, no key stays down.
    let mut released = Ok(());
    for key in held.into_iter().rev() {
        let up = desktop.key(key, false);
        released = released.and(up);
    }
    done.and(released)?;
    pause(SETTLE, abort)?;
    encode(desktop.screenshot()?)
}

fn act(desktop: &mut dyn Desktop, kind: &Kind, abort: &CancellationToken) -> Result<()> {
    match kind {
        Kind::Screenshot => Ok(()),
        Kind::Press => pause(CLICK, abort),
        Kind::Wait => pause(WAIT, abort),
        Kind::Move(to) => desktop.move_to(*to),
        Kind::Click { at, button, count } => {
            desktop.move_to(*at)?;
            pause(CLICK, abort)?;
            for _ in 0..*count {
                desktop.button(*button, true)?;
                thread::sleep(CLICK);
                desktop.button(*button, false)?;
                pause(CLICK, abort)?;
            }
            Ok(())
        }
        Kind::Drag { from, to } => {
            desktop.move_to(*from)?;
            pause(CLICK, abort)?;
            desktop.button(Button::Left, true)?;
            let moved = drag(desktop, *from, *to, abort);
            desktop.button(Button::Left, false)?;
            moved
        }
        Kind::Scroll { at, x, y } => {
            desktop.move_to(*at)?;
            pause(CLICK, abort)?;
            desktop.scroll(*x, *y)
        }
        Kind::Type(text) => {
            for part in text.split_inclusive(['\n', '\t']) {
                pause(LETTER, abort)?;
                let line = part.trim_end_matches(['\n', '\t']);
                let pasted = if line.is_ascii() {
                    None
                } else {
                    desktop.paste(line)
                };
                match pasted {
                    Some(pasted) => pasted?,
                    None => {
                        for letter in line.chars() {
                            pause(LETTER, abort)?;
                            desktop.letter(letter)?;
                        }
                    }
                }
                match part.chars().last() {
                    Some('\n') => tap(desktop, Key::Enter)?,
                    Some('\t') => tap(desktop, Key::Tab)?,
                    _ => {}
                }
            }
            Ok(())
        }
    }
}

fn tap(desktop: &mut dyn Desktop, key: Key) -> Result<()> {
    desktop.key(key, true)?;
    desktop.key(key, false)
}

/// Programs only see a drag if the mouse moves in between.
fn drag(
    desktop: &mut dyn Desktop,
    from: Point,
    to: Point,
    abort: &CancellationToken,
) -> Result<()> {
    for step in 1..=DRAG_STEPS {
        pause(LETTER * 2, abort)?;
        let part = f64::from(step) / f64::from(DRAG_STEPS);
        desktop.move_to(Point {
            x: (to.x - from.x).mul_add(part, from.x),
            y: (to.y - from.y).mul_add(part, from.y),
        })?;
    }
    pause(CLICK, abort)
}

fn encode(screen: RgbImage) -> Result<Vec<u8>> {
    let (width, height) = screen.dimensions();
    let longest = width.max(height);
    let screen = if longest > MAX_SIDE {
        let side = |side: u32| (side * MAX_SIDE / longest).max(1);
        imageops::resize(
            &screen,
            side(width),
            side(height),
            imageops::FilterType::Triangle,
        )
    } else {
        screen
    };
    let mut picture = Vec::new();
    screen.write_with_encoder(JpegEncoder::new_with_quality(&mut picture, QUALITY))?;
    Ok(picture)
}

#[cfg(test)]
mod tests;

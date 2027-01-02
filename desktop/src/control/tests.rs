use std::sync::atomic::AtomicUsize;

use tokio::time::timeout;

use super::*;

const PATIENCE: Duration = Duration::from_secs(10);

/// What has happened, in the order.
type Log = Arc<Mutex<Vec<String>>>;

#[derive(Default)]
struct Fake {
    log: Log,
    opened: AtomicUsize,
    has_no_border: bool,
    /// With a place for the border, whether it is in the screenshots.
    shows_border: Option<bool>,
    /// Of the button on the screen.
    stop: Mutex<Option<Stop>>,
}

struct FakeDesktop(Log, Option<bool>);

struct FakeBorder(Log);

fn say(log: &Log, what: impl Into<String>) {
    lock(log).push(what.into());
}

impl Drop for FakeBorder {
    fn drop(&mut self) {
        say(&self.0, "no border");
    }
}

impl Place for Fake {
    fn open(&self, _: &CancellationToken, _: &Stop) -> Result<Box<dyn Desktop>> {
        self.opened.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(FakeDesktop(
            Arc::clone(&self.log),
            self.shows_border,
        )))
    }

    fn show_border(&self, _: Option<Area>, stop: &Stop) -> Result<Box<dyn Any>> {
        if self.has_no_border {
            bail!("no place for it");
        }
        say(&self.log, "border");
        *lock(&self.stop) = Some(Stop::clone(stop));
        Ok(Box::new(FakeBorder(Arc::clone(&self.log))))
    }

    fn hide_window(&self) -> bool {
        say(&self.log, "hide");
        true
    }

    fn show_window(&self) {
        say(&self.log, "show");
    }
}

impl Desktop for FakeDesktop {
    fn area(&self) -> Option<Area> {
        self.1.map(|_| Area {
            x: 0,
            y: 0,
            width: 3080,
            height: 1000,
        })
    }

    fn screenshot(&mut self) -> Result<RgbImage> {
        let color = if self.1 == Some(true) { GOLD } else { [0; 3] };
        Ok(RgbImage::from_pixel(3080, 1000, image::Rgb(color)))
    }

    fn move_to(&mut self, to: Point) -> Result<()> {
        say(&self.0, format!("move {} {}", to.x, to.y));
        Ok(())
    }

    fn button(&mut self, button: Button, is_down: bool) -> Result<()> {
        say(&self.0, format!("{button:?} {is_down}"));
        Ok(())
    }

    fn scroll(&mut self, _: i32, _: i32) -> Result<()> {
        bail!("no wheel")
    }

    fn key(&mut self, key: Key, is_down: bool) -> Result<()> {
        say(&self.0, format!("{key:?} {is_down}"));
        Ok(())
    }

    fn letter(&mut self, letter: char) -> Result<()> {
        say(&self.0, letter);
        Ok(())
    }
}

fn setup(fake: Fake) -> (Arc<Fake>, Arc<Control>) {
    let fake = Arc::new(fake);
    let control = Control::new(Arc::<Fake>::clone(&fake));
    (fake, control)
}

fn action(kind: Kind, keys: &[Key]) -> Action {
    Action {
        kind,
        keys: keys.into(),
    }
}

async fn run(control: &Arc<Control>, kind: Kind) -> Result<Vec<u8>, String> {
    let action = action(kind, &[]);
    let done = control.run(action, CancellationToken::new());
    timeout(PATIENCE, done).await.unwrap()
}

const AT: Point = Point { x: 0.5, y: 0.25 };
const CLICK_LEFT: Kind = Kind::Click {
    at: AT,
    button: Button::Left,
    count: 1,
};

#[tokio::test]
async fn the_border_is_there_from_the_beginning_to_the_end() {
    let (fake, control) = setup(Fake::default());
    let picture = run(&control, CLICK_LEFT).await.unwrap();
    let picture = image::load_from_memory(&picture).unwrap();
    assert_eq!((picture.width(), picture.height()), (1540, 500));
    assert!(control.is_active());
    run(&control, Kind::Screenshot).await.unwrap();
    control.finish().await;
    assert!(!control.is_active());
    let expected = [
        "hide",
        "border",
        "hide",
        "move 0.5 0.25",
        "Left true",
        "Left false",
        "hide",
        "no border",
        "show",
    ];
    assert_eq!(*lock(&fake.log), expected);
    // Another answer begins again, also if the user has pressed the button too late.
    control.stop().await;
    run(&control, Kind::Screenshot).await.unwrap();
    assert_eq!(fake.opened.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn nothing_is_clicked_without_a_border() {
    let (fake, control) = setup(Fake {
        has_no_border: true,
        ..Fake::default()
    });
    let error = run(&control, CLICK_LEFT).await.unwrap_err();
    assert!(error.contains("golden border"), "{error}");
    assert_eq!(*lock(&fake.log), ["hide", "show"]);
    assert!(!control.is_active());
}

#[tokio::test]
async fn nothing_is_clicked_before_the_border_is_seen() {
    let (fake, control) = setup(Fake {
        shows_border: Some(false),
        ..Fake::default()
    });
    let error = run(&control, CLICK_LEFT).await.unwrap_err();
    assert!(error.contains("does not appear"), "{error}");
    assert_eq!(*lock(&fake.log), ["hide", "border", "no border", "show"]);

    let (_, control) = setup(Fake {
        shows_border: Some(true),
        ..Fake::default()
    });
    run(&control, CLICK_LEFT).await.unwrap();
}

#[tokio::test]
async fn the_button_stops_it_until_the_answer_is_over() {
    let (fake, control) = setup(Fake::default());
    run(&control, Kind::Screenshot).await.unwrap();
    let stop = lock(&fake.stop).clone().unwrap();
    let typing = {
        let control = Arc::clone(&control);
        tokio::spawn(async move { run(&control, Kind::Type("x".repeat(100_000))).await })
    };
    while !lock(&fake.log).iter().any(|what| what == "x") {
        sleep(Duration::from_millis(1)).await;
    }
    stop();
    let error = timeout(PATIENCE, typing).await.unwrap().unwrap();
    assert_eq!(error.unwrap_err(), STOPPED);
    assert_eq!(lock(&fake.log).last().unwrap(), "show");
    assert!(!control.is_active());
    assert_eq!(run(&control, CLICK_LEFT).await.unwrap_err(), STOPPED);
    assert_eq!(fake.opened.load(Ordering::SeqCst), 1);
    control.finish().await;
    run(&control, CLICK_LEFT).await.unwrap();
}

#[tokio::test]
async fn a_cancelled_call_ends_at_once() {
    let (fake, control) = setup(Fake::default());
    let cancelled = CancellationToken::new();
    let typing = {
        let (control, cancelled) = (Arc::clone(&control), cancelled.clone());
        let typing = action(Kind::Type("x".repeat(100_000)), &[Key::Shift]);
        tokio::spawn(async move { control.run(typing, cancelled).await })
    };
    while !lock(&fake.log).iter().any(|what| what == "x") {
        sleep(Duration::from_millis(1)).await;
    }
    cancelled.cancel();
    let done = timeout(PATIENCE, typing).await.unwrap().unwrap();
    assert!(done.is_err());
    let log = lock(&fake.log).clone();
    assert!(log.ends_with(&["Shift false", "no border", "show"].map(String::from)));
}

#[tokio::test]
async fn a_model_that_forgets_it_loses_it() {
    let (fake, control) = setup(Fake::default());
    run(&control, Kind::Screenshot).await.unwrap();
    let ended = async {
        while control.is_active() {
            sleep(Duration::from_millis(5)).await;
        }
    };
    timeout(PATIENCE, ended).await.unwrap();
    assert_eq!(lock(&fake.log).last().unwrap(), "show");
    // It can go on.
    run(&control, Kind::Screenshot).await.unwrap();
}

#[tokio::test]
async fn keys_do_not_stay_down_after_an_error() {
    let (fake, control) = setup(Fake::default());
    let scroll = Kind::Scroll { at: AT, x: 0, y: 1 };
    let scroll = action(scroll, &[Key::Control, Key::Shift]);
    let done = control.run(scroll, CancellationToken::new()).await;
    assert!(done.unwrap_err().contains("no wheel"));
    let log = lock(&fake.log).clone();
    assert!(log.ends_with(&["Shift false", "Control false"].map(String::from)));
    assert!(control.is_active(), "the model can try something else");
}

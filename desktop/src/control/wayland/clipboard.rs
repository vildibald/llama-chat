//! Writes text through the clipboard, for letters that the keyboard does not have.

use std::{
    fs::File,
    io::{Read as _, Write as _},
    os::fd::OwnedFd,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use anyhow::{Result, bail};
use ashpd::desktop::{
    Session,
    clipboard::{Clipboard as Portal, RequestClipboardOptions, SetSelectionOptions},
    remote_desktop::RemoteDesktop,
};
use futures_util::StreamExt as _;
use tokio::{
    runtime::Handle,
    sync::oneshot,
    task::{AbortHandle, spawn_blocking},
    time::{sleep, timeout},
};

use crate::control::lock;

const TEXT: &str = "text/plain;charset=utf-8";
const TYPES: [&str; 2] = [TEXT, "UTF8_STRING"];
/// The desktop itself takes a copy first.
const COPIED: Duration = Duration::from_millis(200);
/// For a program to ask for the text, and then to insert it.
const PATIENCE: Duration = Duration::from_millis(1500);
const INSERTED: Duration = Duration::from_millis(150);

pub struct Clipboard {
    portal: Arc<Portal>,
    session: Arc<Session<RemoteDesktop>>,
    /// What programs get.
    text: Arc<Mutex<String>>,
    /// What the user or the model had copied. The system does not let a session read its own text.
    copied: Mutex<Option<String>>,
    /// How often one has got it.
    taken: Arc<AtomicU32>,
    /// Gives it to them.
    give: AbortHandle,
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        self.give.abort();
    }
}

/// Before the system asks the user.
pub async fn request(session: &Session<RemoteDesktop>) -> Result<()> {
    let portal = Portal::new().await?;
    Ok(portal
        .request(session, RequestClipboardOptions::default())
        .await?)
}

impl Clipboard {
    pub async fn open(session: Arc<Session<RemoteDesktop>>) -> Result<Self> {
        let portal = Arc::new(Portal::new().await?);
        let text = Arc::<Mutex<String>>::default();
        let taken = Arc::<AtomicU32>::default();
        let all = (
            Arc::clone(&portal),
            Arc::clone(&session),
            Arc::clone(&text),
            Arc::clone(&taken),
        );
        let (ready, is_ready) = oneshot::channel();
        let give = tokio::spawn(async move {
            let (portal, session, text, taken) = all;
            let wanted = portal.receive_selection_transfer::<RemoteDesktop>().await;
            let wanted = match wanted {
                Ok(wanted) => wanted,
                Err(error) => {
                    let _ = ready.send(Err(error));
                    return;
                }
            };
            let _ = ready.send(Ok(()));
            let mut wanted = Box::pin(wanted);
            while let Some((_, _, serial)) = wanted.next().await {
                let text = lock(&text).clone();
                let given = async {
                    let to = portal.selection_write(&session, serial).await?;
                    spawn_blocking(move || {
                        File::from(OwnedFd::from(to)).write_all(text.as_bytes())
                    })
                    .await??;
                    anyhow::Ok(())
                };
                let is_given = given.await.is_ok();
                let _ = portal
                    .selection_write_done(&session, serial, is_given)
                    .await;
                if is_given {
                    taken.fetch_add(1, Ordering::SeqCst);
                }
            }
        });
        let clipboard = Self {
            portal,
            session,
            text,
            copied: Mutex::default(),
            taken,
            give: give.abort_handle(),
        };
        is_ready.await??;
        Ok(clipboard)
    }

    /// `press` presses the keys for it.
    pub fn paste(
        &self,
        runtime: &Handle,
        line: &str,
        press: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        if let Some(copied) = runtime.block_on(self.read()) {
            *lock(&self.copied) = Some(copied);
        }
        runtime.block_on(self.offer(line))?;
        let taken_before = self.taken.load(Ordering::SeqCst);
        press()?;
        let is_taken = runtime.block_on(async {
            let taken = async {
                while self.taken.load(Ordering::SeqCst) == taken_before {
                    sleep(Duration::from_millis(10)).await;
                }
            };
            let is_taken = timeout(PATIENCE, taken).await.is_ok();
            sleep(INSERTED).await;
            is_taken
        });
        if !is_taken {
            bail!(
                "the program has not taken {line:?} with ctrl+v. It is in the clipboard now. A \
                 terminal takes it with ctrl+shift+v"
            );
        }
        // What the user has copied. Only text, as nothing else can be read in a simple way.
        let copied = lock(&self.copied).clone();
        if let Some(copied) = copied {
            runtime.block_on(self.offer(&copied))?;
        }
        Ok(())
    }

    async fn offer(&self, text: &str) -> Result<()> {
        text.clone_into(&mut lock(&self.text));
        let options = SetSelectionOptions::default().set_mime_types(&TYPES);
        self.portal.set_selection(&self.session, options).await?;
        sleep(COPIED).await;
        Ok(())
    }

    pub async fn read(&self) -> Option<String> {
        let read = async {
            let from = self.portal.selection_read(&self.session, TEXT).await?;
            let text = spawn_blocking(move || {
                let mut text = String::new();
                File::from(OwnedFd::from(from))
                    .read_to_string(&mut text)
                    .map(|_| text)
            });
            anyhow::Ok(text.await??)
        };
        timeout(PATIENCE, read).await.ok()?.ok()
    }
}

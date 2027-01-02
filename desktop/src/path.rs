//! Where the programs of the user are. An app that was not started in a terminal does not know the
//! folders that the shell adds, such as the one with `uvx`.

use std::{env, ffi::OsString};

/// Windows gives all programs the same one.
#[cfg(windows)]
#[allow(clippy::unused_async, reason = "the other systems have to wait")]
pub async fn of_user() -> Option<OsString> {
    env::var_os("PATH")
}

#[cfg(unix)]
pub async fn of_user() -> Option<OsString> {
    let own = env::var_os("PATH");
    let shell = env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into());
    shell::path(&shell).await.or(own)
}

#[cfg(unix)]
mod shell {
    use std::{
        ffi::{OsStr, OsString},
        os::unix::ffi::{OsStrExt as _, OsStringExt as _},
        process::Stdio,
        time::Duration,
    };

    use tokio::{process::Command, time::timeout};

    /// Some shells load a lot.
    const PATIENCE: Duration = Duration::from_secs(5);

    pub async fn path(shell: &OsStr) -> Option<OsString> {
        let output = Command::new(shell)
            // `env` instead of `echo`, because shells have formats of their own.
            .args(["-i", "-l", "-c", "/usr/bin/env"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .output();
        let output = timeout(PATIENCE, output).await.ok()?.ok()?;
        find(&output.stdout)
    }

    /// The last one, because the files of the shell can write something before.
    fn find(output: &[u8]) -> Option<OsString> {
        let mut lines = output.split(|byte| *byte == b'\n').rev();
        let path = lines.find_map(|line| line.strip_prefix(b"PATH="))?;
        let path = OsStr::from_bytes(path);
        (!path.is_empty()).then(|| OsString::from_vec(path.as_bytes().to_vec()))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn finds_the_path_between_other_lines() {
            let output = b"Welcome!\nPATH=/wrong\nHOME=/home/a\nPATH=/a b:/c\nX=1\n";
            assert_eq!(find(output), Some("/a b:/c".into()));
            assert_eq!(find(b"MYPATH=/a\nPATH=\n"), None);
        }

        #[test]
        fn asks_a_real_shell() {
            let found = tauri::async_runtime::block_on(path(OsStr::new("/bin/bash")));
            assert!(found.is_some());
            let found = tauri::async_runtime::block_on(path(OsStr::new("/does/not/exist")));
            assert_eq!(found, None);
        }
    }
}

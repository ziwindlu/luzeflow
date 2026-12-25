use super::{client::Clients, enable, restore, write_private, Active, Settings};
use crate::gateway::{receive, send, Reply, Request, Resident};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path, time::Duration};
use tokio::{
    io::AsyncReadExt,
    net::{UnixListener, UnixStream},
    signal::unix::Signal,
    time::timeout,
};

// Only a successful explicit request creates this root-owned record. An overlay
// (including one restored from another Mac) never authorizes a boot-time start.
#[derive(Serialize, Deserialize)]
struct Desired {
    uid: u32,
    mac: String,
    settings: Settings,
}

impl Desired {
    async fn resume(&self, uid: u32, journal: &Path) -> Result<Active, String> {
        if self.uid != uid || !self.settings.resident() {
            return Err("常驻网关授权已变化，请先停止再启用。".into());
        }
        enable(self.settings.clone(), journal, Some(&self.mac)).await
    }
}

fn report(active: &Active) -> Reply {
    Reply::Resident(Resident {
        settings: active.settings.clone(),
        interface: Some(active.interface.clone()),
        egress: Some(active.egress.interface.clone()),
        message: None,
    })
}

fn load(path: &Path) -> Result<Option<Desired>, String> {
    match fs::read(path) {
        Ok(data) => serde_json::from_slice(&data)
            .map(Some)
            .map_err(|_| "常驻配置损坏，请停止后重新启用。".into()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.to_string()),
    }
}

async fn disable(path: &Path, journal: &Path) -> Reply {
    if let Err(error) = fs::remove_file(path) {
        if error.kind() != io::ErrorKind::NotFound {
            return Reply::Failed {
                message: error.to_string(),
            };
        }
    }
    match restore(journal).await {
        Ok(()) => Reply::Stopped,
        Err(message) => Reply::Failed { message },
    }
}

async fn next(listener: &UnixListener, clients: &Clients) -> Result<(UnixStream, Request), String> {
    loop {
        let (mut stream, _) = listener.accept().await.map_err(|e| e.to_string())?;
        if clients.accepts(&stream) {
            if let Ok(Ok(request)) = timeout(Duration::from_secs(2), receive(&mut stream)).await {
                return Ok((stream, request));
            }
        }
    }
}

async fn session(
    mut stream: UnixStream,
    active: Active,
    journal: &Path,
    terminate: &mut Signal,
) -> bool {
    let reply = Reply::Running {
        interface: active.interface.clone(),
        egress_interface: active.egress.interface.clone(),
    };
    let mut shutdown = false;
    let mut byte = [0];
    let failed = if send(&mut stream, &reply).await.is_ok() {
        tokio::select! {
            _ = terminate.recv() => { shutdown = true; None },
            _ = stream.read(&mut byte) => None,
            error = active.monitor() => Some(error),
        }
    } else {
        drop(active);
        None
    };
    let reply = match restore(journal).await {
        Ok(()) => failed.map_or(Reply::Stopped, |message| Reply::Failed { message }),
        Err(message) => Reply::Failed { message },
    };
    let _ = send(&mut stream, &reply).await;
    shutdown
}

pub(super) async fn serve(
    uid: u32,
    clients: &Clients,
    listener: &UnixListener,
    journal: &Path,
    terminate: &mut Signal,
) -> Result<(), String> {
    let path = journal.with_file_name("resident.json");
    let mut desired = load(&path);
    let mut running = None;
    loop {
        let mut retry = false;
        let status = match &desired {
            Ok(Some(record)) => {
                let result = match running.take() {
                    Some(active) => Ok(active),
                    None => record.resume(uid, journal).await,
                };
                match result {
                    Ok(active) => {
                        let response = report(&active);
                        running = Some(active);
                        response
                    }
                    Err(message) => {
                        retry = true;
                        Reply::Resident(Resident {
                            settings: record.settings.clone(),
                            interface: None,
                            egress: None,
                            message: Some(format!("常驻网关等待重试。{message}")),
                        })
                    }
                }
            }
            Ok(None) => Reply::Ready {
                recovery_required: journal.exists(),
            },
            Err(_) => Reply::Ready {
                recovery_required: true,
            },
        };
        let mut monitor = Box::pin(async move {
            match running.take() {
                Some(active) => active.monitor().await,
                None => std::future::pending().await,
            }
        });
        running = None;
        let mut closing = false;
        let mut stopping = None;
        let wait = tokio::time::sleep(Duration::from_secs(15));
        tokio::pin!(wait);
        loop {
            let (mut stream, request) = tokio::select! {
                _ = terminate.recv() => { closing = true; break },
                error = &mut monitor => { eprintln!("resident gateway: {error}"); break },
                _ = &mut wait, if retry => break,
                incoming = next(listener, clients) => incoming?,
            };
            let response = match request {
                Request::Status => {
                    let _ = send(&mut stream, &status).await;
                    continue;
                }
                Request::DisableGateway => {
                    stopping = Some(stream);
                    break;
                }
                _ if !matches!(desired, Ok(None)) => {
                    let reply = Reply::Failed {
                        message: "请先停止常驻网关。".into(),
                    };
                    let _ = send(&mut stream, &reply).await;
                    continue;
                }
                Request::EnableGateway { settings } if !settings.resident() => {
                    match enable(settings, journal, None).await {
                        Ok(active) => {
                            if session(stream, active, journal, terminate).await {
                                return Ok(());
                            }
                            break;
                        }
                        Err(message) => Reply::Failed { message },
                    }
                }
                Request::EnableResident { settings } if settings.resident() => {
                    match enable(settings.clone(), journal, None).await {
                        Ok(active) => {
                            let record = Desired {
                                uid,
                                mac: active.mac.clone(),
                                settings,
                            };
                            let saved = serde_json::to_vec(&record)
                                .map_err(io::Error::from)
                                .and_then(|bytes| write_private(&path, &bytes));
                            match saved {
                                Ok(()) => {
                                    desired = Ok(Some(record));
                                    let _ = send(&mut stream, &report(&active)).await;
                                    running = Some(active);
                                    break;
                                }
                                Err(error) => {
                                    drop(active);
                                    let _ = restore(journal).await;
                                    Reply::Failed {
                                        message: error.to_string(),
                                    }
                                }
                            }
                        }
                        Err(message) => Reply::Failed { message },
                    }
                }
                _ => Reply::Failed {
                    message: "常驻网关请求与模式不符。".into(),
                },
            };
            let _ = send(&mut stream, &response).await;
            break;
        }
        drop(monitor);
        if let Some(mut stream) = stopping {
            let reply = disable(&path, journal).await;
            desired = load(&path);
            let _ = send(&mut stream, &reply).await;
        } else if running.is_none() && (closing || matches!(status, Reply::Resident { .. })) {
            if let Err(error) = restore(journal).await {
                eprintln!("gateway recovery: {error}")
            }
        }
        if closing {
            return Ok(());
        }
    }
}

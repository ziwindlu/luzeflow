use super::access::{Command, NetworkError, State, Tunnel};
use super::{restore_selections, storage_error, Workbench};

impl Workbench {
    fn persist_modes(&self) -> Result<(), String> {
        self.state
            .sync_network_modes(self.network.proxy.confirmed(), self.network.tun.confirmed())
            .map_err(storage_error)
    }

    async fn require_listener(&mut self) -> Result<u16, NetworkError> {
        let port = self.current()?.prepared.mixed_port;
        if !self.kernel.is_running() || !self.kernel.listeners_ready().await {
            return Err(NetworkError::kernel(
                "请先启动 Clash Meta 内核，等待本地代理端口就绪。",
            ));
        }
        Ok(port)
    }

    pub(super) async fn set_system_proxy(&mut self, enabled: bool) -> Result<(), NetworkError> {
        let port = if enabled {
            self.require_listener().await?
        } else {
            0
        };
        self.network.request(Command::Status).await?;
        let operation = if enabled {
            Command::EnableProxy(port)
        } else {
            Command::DisableProxy
        };
        let applied = self.network.request(operation).await;
        let persisted = self.persist_modes();
        applied?;
        if self.network.proxy.confirmed() != Some(enabled) {
            return Err(NetworkError::failed("未能确认系统代理的实际状态。"));
        }
        if let Err(error) = persisted {
            if enabled {
                if let Err(restore) = self.network.request(Command::DisableProxy).await {
                    return Err(NetworkError::failed(format!(
                        "{error}。{}",
                        restore.message
                    )));
                }
            }
            return Err(NetworkError::failed(error));
        }
        Ok(())
    }

    pub(super) async fn set_tun(&mut self, enabled: bool) -> Result<(), NetworkError> {
        if enabled {
            self.require_listener().await?;
        }
        self.network.request(Command::Status).await?;
        if !enabled {
            self.stop_tunnel(true).await?;
            return self.persist_modes().map_err(NetworkError::failed);
        }
        if self.network.tun.state == State::On
            && self.network.tun_kernel
            && self.kernel.tun_ready().await
        {
            return Ok(());
        }
        if self.network.tun.state != State::Off || self.network.tun_kernel {
            return Err(NetworkError::failed("请先恢复上次增强模式的设备和路由。"));
        }
        if let Err(mut error) = self.enable_tunnel().await {
            if let Err(recovery) = self.stop_tunnel(true).await {
                error.message = format!("{}。{}", error.message, recovery.message);
            }
            if let Err(storage) = self.persist_modes() {
                error.message = format!("{}。{storage}", error.message);
            }
            return Err(error);
        }
        Ok(())
    }

    async fn enable_tunnel(&mut self) -> Result<(), NetworkError> {
        let tunnel = self
            .network
            .request(Command::PrepareTun)
            .await?
            .ok_or_else(|| NetworkError::failed("网络助手未能交接 TUN 设备。"))?;
        self.kernel.stop().await.map_err(NetworkError::kernel)?;
        self.network.tun_kernel = true;
        self.launch_tunnel(tunnel).await?;
        self.network.request(Command::ActivateTun).await?;
        if self.network.tun.state != State::On {
            return Err(NetworkError::failed("增强模式路由尚未就绪。"));
        }
        self.persist_modes().map_err(NetworkError::failed)
    }

    async fn launch_tunnel(&mut self, tunnel: Tunnel) -> Result<(), NetworkError> {
        let prepared = &self.profile.as_ref().ok_or("请先导入 Clash 订阅")?.prepared;
        self.kernel
            .start_tun(
                &prepared.yaml,
                prepared.mixed_port,
                prepared.controller_port,
                &tunnel,
            )
            .await
            .map_err(NetworkError::kernel)?;
        restore_selections(&self.kernel, prepared)
            .await
            .map_err(NetworkError::kernel)?;
        if !self.kernel.tun_ready().await {
            return Err(NetworkError::kernel(
                "Clash Meta 内核未接管已授权的 TUN 设备。",
            ));
        }
        Ok(())
    }

    async fn stop_tunnel(&mut self, restart_plain: bool) -> Result<(), NetworkError> {
        if self.network.tun.state != State::Off {
            self.network.request(Command::WithdrawTun).await?;
        }
        let replaced_kernel = self.network.tun_kernel;
        if replaced_kernel {
            self.kernel.stop().await.map_err(NetworkError::kernel)?;
            self.network.tun_kernel = false;
        }
        let released = self.network.request(Command::DisableTun).await;
        if replaced_kernel && restart_plain {
            if let Err(error) = self.start().await {
                let mut issues = vec![format!("普通代理内核恢复失败。{error}")];
                if let Err(error) = released {
                    issues.push(error.message);
                }
                if self.network.proxy.state != State::Off {
                    if let Err(error) = self.network.request(Command::DisableProxy).await {
                        issues.push(error.message);
                    }
                }
                return Err(NetworkError::kernel(issues.join(" ")));
            }
        }
        released?;
        if self.network.tun.state != State::Off {
            return Err(NetworkError::failed("增强模式仍有待回收的设备或路由。"));
        }
        Ok(())
    }

    pub(super) async fn stop(&mut self) -> Result<(), String> {
        if self.network.proxy.state != State::Off {
            self.network
                .request(Command::DisableProxy)
                .await
                .map_err(|error| error.message)?;
            if self.network.proxy.state != State::Off {
                return Err("系统代理尚待恢复。".into());
            }
        }
        if self.network.tun_kernel || self.network.tun.state != State::Off {
            self.stop_tunnel(false)
                .await
                .map_err(|error| error.message)?;
        }
        self.kernel.stop().await?;
        self.persist_modes()
    }

    pub(super) async fn check_network(&mut self) {
        if !self.network.needs_check() || self.closing {
            return;
        }
        if let Err(error) = self.network.request(Command::Status).await {
            if self.network.needs_check() {
                self.last_error = Some(error.message);
            }
            return;
        }
        let running = self.kernel.is_running();
        let listener = running && self.kernel.listeners_ready().await;
        if !listener && self.network.proxy.state == State::On {
            if let Err(error) = self.network.request(Command::DisableProxy).await {
                self.last_error = Some(error.message);
            } else {
                self.last_error = Some("代理端口已离线，已恢复系统代理设置。".into());
            }
        }
        if self.network.tun_kernel
            && (self.network.tun.state != State::On || !listener || !self.kernel.tun_ready().await)
        {
            let reason = self
                .network
                .tun
                .message
                .clone()
                .unwrap_or_else(|| "增强模式设备或路由已变化。".into());
            match self.stop_tunnel(running).await {
                Ok(()) => self.last_error = Some(reason),
                Err(error) => self.last_error = Some(format!("{reason} {}", error.message)),
            }
        } else if !self.network.tun_kernel && self.network.tun.state == State::On {
            if let Err(error) = self.stop_tunnel(false).await {
                self.last_error = Some(error.message);
            }
        }
        if let Err(error) = self.persist_modes() {
            self.last_error = Some(error);
        }
    }
}

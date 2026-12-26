use crate::*;
use egui::*;
use egui_phosphor::regular as ic;

const ROLES: [&str; 3] = ["viewer", "editor", "agent"];

#[derive(Default)]
pub struct Share {
    pub visible: bool,
    label: String,
    role: usize,
    scope: Vec<i64>,
    all: bool,
    creating: bool,
    issued: Option<(String, String)>,
    reveal: bool,
    revoke: Option<String>,
    address: Option<String>,
    feedback: Option<(String, bool, Instant)>,
}

fn local_ip() -> Option<String> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    // UDP connect only selects the outbound interface, it sends no packet.
    socket.connect("192.168.1.1:80").ok()?;
    Some(socket.local_addr().ok()?.ip().to_string())
}

fn role_name(en: bool, role: &str) -> &'static str {
    match role {
        "viewer" => tr(en, "只读", "Viewer"),
        "editor" => tr(en, "编辑", "Editor"),
        "agent" => "Agent",
        _ => tr(en, "未知", "Unknown"),
    }
}

fn cell(ui: &mut Ui, width: f32, text: &str, color: Color32) {
    ui.allocate_ui_with_layout(
        vec2(width, 26.),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_width(width);
            let response = ui.add(Label::new(RichText::new(text).color(color)).truncate());
            if response.rect.width() >= width - 1. {
                response.on_hover_text(text);
            }
        },
    );
}

fn scope_name(en: bool, ids: &[i64], libs: &[Library]) -> String {
    if ids.is_empty() {
        return tr(en, "全部库（含未来）", "All, including future").to_string();
    }
    ids.iter()
        .map(|id| {
            libs.iter().find(|lib| lib.id == *id).map_or_else(
                || format!("{} #{id}", tr(en, "已移除", "Removed")),
                |lib| lib.name.clone(),
            )
        })
        .collect::<Vec<_>>()
        .join(if en { ", " } else { "、" })
}

impl Share {
    fn report(&mut self, msg: &str, error: bool) {
        self.feedback = Some((msg.to_owned(), error, Instant::now()));
    }

    fn copy(&mut self, ui: &Ui, value: String, msg: &str) {
        ui.ctx().copy_text(value);
        self.report(msg, false);
    }

    fn endpoint(&mut self, ui: &mut Ui, en: bool, title: &str, url: String, browser: bool) {
        ui.horizontal(|ui| {
            cell(ui, 72., title, SUB);
            if browser {
                if ui.link(&url).clicked() && platform::open_url(&url).is_err() {
                    self.report(
                        tr(
                            en,
                            "无法打开浏览器，请复制网址。",
                            "Copy the URL and open it in your browser.",
                        ),
                        true,
                    );
                }
            } else {
                ui.monospace(&url);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let action = if browser {
                    tr(en, "复制网址", "Copy URL")
                } else {
                    tr(en, "复制 MCP 地址", "Copy MCP URL")
                };
                if icon(ui, ic::COPY, action, false).clicked() {
                    self.copy(ui, url, tr(en, "已复制地址", "URL copied"));
                }
            });
        });
    }

    fn connection(&mut self, ui: &mut Ui, s: &mut Shared, save: &mut bool, restart: &mut bool) {
        let en = s.prefs.en;
        let t = |a: &'static str, b: &'static str| tr(en, a, b);
        let running = s.service.is_some();
        ui.horizontal(|ui| {
            cell(ui, 78., t("服务端口", "Port"), SUB);
            let port = &mut s.prefs.sharing.port;
            *save |= ui
                .add_enabled(!running, DragValue::new(port).range(1024..=65535))
                .on_disabled_hover_text(t(
                    "停止服务后可修改端口",
                    "Stop the service to change the port",
                ))
                .changed();
            if running {
                ui.label(
                    RichText::new(t("停止服务后可修改", "Stop to change the port"))
                        .small()
                        .color(SUB),
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = if running {
                    t("停止服务", "Stop service")
                } else {
                    t("启动服务", "Start service")
                };
                if ui.button(label).clicked() {
                    s.prefs.serve = !running;
                    *restart = true;
                    self.address = None;
                }
            });
        });
        ui.horizontal(|ui| {
            cell(ui, 78., t("访问设置", "Access"), SUB);
            if ui
                .checkbox(&mut s.prefs.sharing.lan, t("允许局域网", "Allow LAN"))
                .changed()
            {
                *restart = true;
                self.address = None;
            }
            ui.add_space(10.);
            *restart |= ui
                .checkbox(
                    &mut s.prefs.sharing.upload,
                    t("编辑者可上传", "Allow editor uploads"),
                )
                .changed();
        });
        if s.prefs.sharing.lan {
            ui.label(
                RichText::new(t(
                    "局域网使用明文 HTTP。仅在可信网络开启，切勿映射到公网。",
                    "Unencrypted HTTP. Only use a trusted LAN. Never expose this port publicly.",
                ))
                .size(13.)
                .color(ACC),
            );
        }
        if let Some(server) = &s.service {
            let port = server.port();
            bg(PANE, 9, 5).corner_radius(6).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.;
                let local = format!("http://127.0.0.1:{port}");
                self.endpoint(ui, en, t("本机", "Local"), local.clone(), true);
                self.endpoint(ui, en, "MCP", format!("{local}/mcp"), false);
                if s.prefs.sharing.lan {
                    if self.address.is_none() {
                        self.address = local_ip();
                    }
                    if let Some(ip) = &self.address {
                        self.endpoint(
                            ui,
                            en,
                            t("局域网", "LAN"),
                            format!("http://{ip}:{port}"),
                            true,
                        );
                    } else {
                        ui.colored_label(
                            BAD,
                            t(
                                "未找到局域网地址，请检查网络。",
                                "No LAN address found. Check your connection.",
                            ),
                        );
                    }
                }
            });
        }
    }

    fn key_form(&mut self, ui: &mut Ui, en: bool, libs: &[Library]) {
        let t = |a: &'static str, b: &'static str| tr(en, a, b);
        self.scope.retain(|id| libs.iter().any(|lib| lib.id == *id));
        ui.label(
            RichText::new(t("新建访问密钥", "New access key"))
                .size(15.)
                .strong(),
        );
        ui.add_space(1.);
        ui.horizontal(|ui| {
            cell(ui, 78., t("名称", "Name"), SUB);
            let width = ui.available_width() - 68.;
            ui.add(
                TextEdit::singleline(&mut self.label)
                    .id_salt("grant_label")
                    .hint_text(t("设备、使用者或工具名称", "Device, user or tool"))
                    .desired_width(width)
                    .margin(Margin::symmetric(8, 5))
                    .char_limit(64),
            );
            ui.label(
                RichText::new(format!("{}/64", self.label.chars().count()))
                    .color(SUB)
                    .small(),
            );
        });
        ui.horizontal(|ui| {
            cell(ui, 78., t("角色", "Role"), SUB);
            for (index, role) in ROLES.iter().enumerate() {
                ui.radio_value(&mut self.role, index, role_name(en, role));
                ui.add_space(8.);
            }
        });
        ui.indent("permissions", |ui| {
            ui.label(
                RichText::new(match self.role {
                    0 => t(
                        "可浏览、下载原件和通过 MCP 查询素材。",
                        "Browse, download originals and use read-only MCP tools.",
                    ),
                    1 => t(
                        "可下载、编辑和移入回收站。上传需单独开启，不支持 MCP。",
                        "Download, edit or trash assets. Uploads are optional. No MCP.",
                    ),
                    _ => t(
                        "可下载原件，通过 MCP 批量编辑和移入回收站。不能上传。",
                        "Download originals, edit and trash via MCP. No uploads.",
                    ),
                })
                .size(13.)
                .color(SUB),
            );
        });
        ui.horizontal(|ui| {
            cell(ui, 78., t("素材库", "Libraries"), SUB);
            ui.checkbox(
                &mut self.all,
                t(
                    "授权全部库，包括以后添加的库",
                    "All libraries, including future ones",
                ),
            );
        });
        if !self.all {
            if libs.is_empty() {
                ui.label(
                    RichText::new(t(
                        "尚无素材库。添加素材库后即可指定授权范围。",
                        "Add a library to grant access to specific assets.",
                    ))
                    .color(SUB)
                    .size(13.),
                );
            } else {
                bg(PANE, 10, 5).corner_radius(5).show(ui, |ui| {
                    ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
                    ui.spacing_mut().item_spacing.y = 2.;
                    for row in libs.chunks(2) {
                        ui.columns(2, |columns| {
                            for (lib, column) in row.iter().zip(columns) {
                                let mut selected = self.scope.contains(&lib.id);
                                if column
                                    .checkbox(&mut selected, &lib.name)
                                    .on_hover_text(lib.path.display().to_string())
                                    .changed()
                                {
                                    if selected {
                                        self.scope.push(lib.id);
                                    } else {
                                        self.scope.retain(|id| *id != lib.id);
                                    }
                                }
                            }
                        });
                    }
                });
            }
        }
    }

    fn key_list(&mut self, ui: &mut Ui, en: bool, grants: &[server::Grant], libs: &[Library]) {
        let t = |a: &'static str, b: &'static str| tr(en, a, b);
        ui.label(
            RichText::new(format!(
                "{}  ·  {}",
                t("访问密钥", "Access keys"),
                grants.len()
            ))
            .strong()
            .size(15.),
        );
        let name_width = ui.available_width() * 0.34;
        let scope_width = ui.available_width() - name_width - 190.;
        ui.horizontal(|ui| {
            cell(ui, name_width, t("名称", "Name"), SUB);
            cell(ui, 80., t("角色", "Role"), SUB);
            cell(ui, scope_width, t("素材库", "Libraries"), SUB);
        });
        for grant in grants {
            ui.push_id(&grant.id, |ui| {
                ui.horizontal(|ui| {
                    cell(ui, name_width, &grant.label, FG);
                    cell(ui, 80., role_name(en, &grant.role), ACC);
                    cell(ui, scope_width, &scope_name(en, &grant.libraries, libs), FG);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                Button::new(RichText::new(t("撤销", "Revoke")).color(BAD))
                                    .frame_when_inactive(false),
                            )
                            .clicked()
                        {
                            self.revoke = Some(grant.id.clone());
                            self.feedback = None;
                        }
                    });
                });
            });
        }
    }

    fn issued_key(&mut self, ui: &mut Ui, en: bool, grant: &server::Grant, libs: &[Library]) {
        let t = |a: &'static str, b: &'static str| tr(en, a, b);
        ui.label(
            RichText::new(t("访问密钥已生成", "Access key created"))
                .strong()
                .color(OK),
        );
        ui.label(format!(
            "{}  ·  {}  ·  {}",
            grant.label,
            role_name(en, &grant.role),
            scope_name(en, &grant.libraries, libs)
        ));
        ui.label(t(
            "请立即复制并妥善保存。隐藏后无法再次查看密钥。",
            "Copy and save this key now. You cannot retrieve it after hiding it.",
        ));
        ui.add_space(4.);
        let token = &self.issued.as_ref().unwrap().1;
        ui.horizontal(|ui| {
            let width = ui.available_width() - 55.;
            ui.add(
                TextEdit::singleline(&mut token.as_str())
                    .font(TextStyle::Monospace)
                    .password(!self.reveal)
                    .margin(Margin::symmetric(8, 7))
                    .desired_width(width),
            );
            let (glyph, tip) = if self.reveal {
                (ic::EYE_SLASH, t("隐藏密钥", "Hide key"))
            } else {
                (ic::EYE, t("显示密钥", "Reveal key"))
            };
            if icon(ui, glyph, tip, self.reveal).clicked() {
                self.reveal = !self.reveal;
            }
        });
    }
    pub fn show(&mut self, ctx: &Context, s: &mut Shared, libs: &[Library]) {
        if !self.visible {
            return;
        }
        let en = s.prefs.en;
        let t = |a: &'static str, b: &'static str| tr(en, a, b);
        let grants = &s.prefs.sharing.grants;
        if let Some(key) = self
            .revoke
            .as_ref()
            .or_else(|| self.issued.as_ref().map(|pair| &pair.0))
            && !grants.iter().any(|g| g.id == *key)
        {
            self.issued = None;
            self.revoke = None;
            self.report(
                t(
                    "密钥已在其他窗口撤销。",
                    "This key was revoked in another window.",
                ),
                true,
            );
        }
        let issuing = self.issued.is_some();
        let revoking = self.revoke.is_some();
        let form = !issuing && !revoking && (self.creating || grants.is_empty());
        let mut save = false;
        let mut restart = false;
        let mut close = false;
        let frame = Frame::popup(&ctx.style())
            .fill(BAR)
            .stroke(Stroke::NONE)
            .inner_margin(Margin::symmetric(20, 16))
            .corner_radius(10);
        let modal = Modal::new(ctx.viewport_id().0.with("access")).frame(frame).show(ctx, |ui| {
            let view = ctx.content_rect();
            ui.set_width((view.width() - 94.).clamp(490., 544.));
            ui.spacing_mut().item_spacing = vec2(8., 5.);
            ui.horizontal(|ui| {
                ui.label(RichText::new(ic::GLOBE).color(ACC).size(21.));
                ui.heading(t("网页与 Agent 访问", "Web & Agent access"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = icon(ui, ic::X, t("关闭", "Close"), false).clicked();
                    let (color, status) = if s.service.is_some() {
                        (OK, t("运行中","Running"))
                    } else if s.prefs.serve {
                        (BAD, t("启动失败","Failed to start"))
                    } else {
                        (SUB, t("已停止","Stopped"))
                    };
                    ui.label(RichText::new(status).color(color).size(13.));
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(7.), Sense::hover());
                    ui.painter().circle_filled(rect.center(), 3.5, color);
                });
            });
            ui.add_space(4.);
            ScrollArea::vertical().id_salt(("access_body", form, issuing, revoking))
                .max_height((view.height() - 191.).clamp(174., 412.))
                .auto_shrink([false, true]).show(ui, |ui| {
                ui.set_width(ui.available_width() - 8.);
                if !revoking && !issuing && !self.creating {
                    self.connection(ui, s, &mut save, &mut restart);
                    line(ui);
                }
                let grants = &s.prefs.sharing.grants;
                if let Some(g) = grants.iter().find(|g| Some(&g.id) == self.revoke.as_ref()) {
                    ui.label(RichText::new(format!("{}「{}」?", t("撤销密钥", "Revoke key "), g.label)).strong().size(16.));
                    ui.label(format!("{}  ·  {}", role_name(en, &g.role), scope_name(en, &g.libraries, libs)));
                    ui.label(t("此密钥将永久失效，已连接的用户需要重新登录。其他密钥仍然有效。", "This key will stop working permanently. All users must sign in again. Other keys remain valid."));
                } else if let Some(g) = grants.iter().find(|g| Some(&g.id) == self.issued.as_ref().map(|pair| &pair.0)) {
                    self.issued_key(ui, en, g, libs);
                } else if form {
                    self.key_form(ui, en, libs);
                } else {
                    self.key_list(ui, en, grants, libs);
                }
            });
            ui.add_space(4.);
            let missing = if form && self.label.trim().is_empty() {
                Some(t("请输入密钥名称", "Enter a key name"))
            } else if form && !self.all && self.scope.is_empty() {
                Some(t("请选择授权的素材库","Select at least one library"))
            } else { None };
            let warning = if s.service.is_some() && !issuing && !revoking {
                t("更改访问设置或授权会结束当前会话。", "Changing access or keys ends current sessions.")
            } else if !form && !issuing && !revoking {
                t("启动服务后即可使用密钥登录。", "Start the service to sign in with a key.")
            } else { "" };
            if let Some((msg, is_error, at)) = &self.feedback
                && (*is_error || at.elapsed() < Duration::from_secs(3)) {
                ui.add(Label::new(RichText::new(msg).size(13.).color(if *is_error {BAD} else {OK})).truncate()).on_hover_text(msg);
                if !is_error { ctx.request_repaint_after(Duration::from_secs(3).saturating_sub(at.elapsed())); }
            } else {
                ui.label(RichText::new(missing.unwrap_or(warning)).small().color(SUB));
            }
            ui.horizontal(|ui| {
                if !issuing && !revoking && !self.creating
                    && ui.add(Button::new(format!("{}  {}",ic::FOLDER_OPEN, t("审计日志","Audit log"))).frame_when_inactive(false)).clicked() {
                    let log = s.dir.join("access.jsonl");
                    if platform::reveal(if log.exists() { &log } else { &s.dir }).is_err() {
                        self.report(t("无法打开日志目录，请检查本机访问权限。","Cannot open the log folder. Check local permissions."), true);
                    } else if !log.exists() {
                        self.report(t("暂无记录，已打开日志目录。", "No events yet. Opened the log folder."), false);
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(id) = &self.revoke {
                        if ui.add(Button::new(RichText::new(t("撤销密钥", "Revoke key")).color(BAD))).clicked() {
                            s.prefs.sharing.grants.retain(|g| g.id != *id);
                            self.revoke = None;
                            self.report(t("已撤销密钥","Key revoked"), false);
                            restart = true;
                        }
                        if ui.button(t("取消","Cancel")).clicked() { self.revoke = None; }
                    } else if let Some((_, token)) = &self.issued {
                        if ui.add(primary(t("复制密钥","Copy key"))).clicked() {
                            self.copy(ui, token.clone(), t("密钥已复制，请保存到安全位置。","Key copied. Store it securely."));
                        }
                        if ui.button(t("已保存，隐藏密钥","Done, hide key")).clicked() {
                            self.issued = None;
                            self.feedback = None;
                            self.reveal = false;
                        }
                    } else if form {
                        if ui.add_enabled(missing.is_none(), primary(t("生成密钥","Create key"))).clicked() {
                            let scope = if self.all { Vec::new() } else { self.scope.clone() };
                            let (grant, token) = server::Grant::issue(self.label.trim().to_owned(), ROLES[self.role].into(), scope);
                            self.issued = Some((grant.id.clone(), token));
                            s.prefs.sharing.grants.push(grant);
                            self.label.clear();
                            self.scope.clear();
                            self.all = false;
                            self.role = 0;
                            self.creating = false;
                            self.reveal = false;
                            self.feedback = None;
                            restart = true;
                        }
                        if self.creating && ui.button(t("取消","Cancel")).clicked() {
                            self.creating = false;
                        }
                    } else if ui.add(primary(format!("{}  {}", ic::PLUS, t("新建密钥", "New key")))).clicked() {
                        self.creating = true;
                        self.feedback = None;
                    }
                });
            });
        });
        if restart || save {
            let begin = Instant::now();
            if restart {
                s.restart();
            }
            s.save();
            if let Some((_, true, at)) = &s.notice
                && *at >= begin
            {
                let msg = if s.service.is_none() && s.prefs.serve {
                    t(
                        "服务启动失败，请更换端口并检查网络权限。",
                        "Could not start. Try another port and check network permissions.",
                    )
                } else {
                    t(
                        "设置未保存。请检查数据目录的写入权限。",
                        "Settings were not saved. Check write access to the data folder.",
                    )
                };
                self.report(msg, true);
            } else if self.feedback.as_ref().is_some_and(|(_, bad, _)| *bad) {
                self.feedback = None;
            }
        }
        if close || (modal.should_close() && !modal.backdrop_response.clicked()) {
            if issuing {
                self.report(
                    t(
                        "请先保存密钥，再选择「已保存，隐藏密钥」。",
                        "Save the key, then choose Done, hide key.",
                    ),
                    false,
                );
            } else if revoking || self.creating {
                self.revoke = None;
                self.creating = false;
            } else {
                self.visible = false;
                self.address = None;
                self.feedback = None;
            }
        } else if modal.backdrop_response.clicked() && !form && !issuing && !revoking {
            self.visible = false;
            self.feedback = None;
            self.address = None;
        }
    }
}

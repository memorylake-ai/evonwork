use crate::*;
use rusqlite::OptionalExtension;
use upstream::{unavailable, Endpoint};

pub(crate) fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
// Startup joins these status probes. A stalled loopback listener must not
// consume two consecutive network timeouts before local pages become usable.
// Leave generation, worker warmup and remote endpoints on their own deadlines.
const LOCAL_PROBE: Duration = Duration::from_millis(500);
async fn diagnostics(host: &Host, e: &Endpoint) -> Reply {
    let probe = read_diagnostics(host, e);
    if !upstream::local(&e.url) {
        return probe.await;
    }
    match tokio::time::timeout(LOCAL_PROBE, probe).await {
        Ok(result) => result,
        Err(_) => ok(
            json!({"online":false,"local_host":true,"reason":"Local server status check timed out. Retrying automatically."}),
        ),
    }
}
async fn read_diagnostics(host: &Host, e: &Endpoint) -> Reply {
    if let Ok(mut report) = e.read(&host.client, "/nano/diagnostics").await {
        if let Some(obj) = report.as_object_mut() {
            obj.remove("verified_report_id");
            if let Some(id) =
                engine::reports::verified_id(host, e, obj.get("runtime_id").unwrap_or(&Value::Null))
            {
                obj.insert("verified_report_id".into(), json!(id));
            }
            obj.insert("online".into(), json!(true));
            return ok(report);
        }
    }
    if let Ok(models) = e.read(&host.client, "/v1/models").await {
        return ok(json!({"online":true,"external":true,"model":models["data"][0]["id"]}));
    }
    ok(
        json!({"online":false,"local_host":upstream::local(&e.url),"reason":"Inference service is unavailable"}),
    )
}
fn local_only(db: &Store, url: &str) -> Result<(), Fault> {
    if settings::local_endpoint(db)? != url {
        return Err(Fault(
            StatusCode::FORBIDDEN,
            "Select the local engine first",
        ));
    }
    Ok(())
}
async fn local_status(h: &Arc<Host>, endpoint: &Endpoint) -> Reply {
    if !upstream::local(&endpoint.url) {
        return ok(json!({"online":false}));
    }
    let mut summary = tokio::time::timeout(
        LOCAL_PROBE,
        endpoint.read(&h.client, "/nano/service-summary"),
    )
    .await
    .ok()
    .and_then(Result::ok)
    .filter(Value::is_object);
    let startup = h.engine.progress();
    let owned = h.engine.owned_id();
    let host = h.clone();
    let endpoint = endpoint.clone();
    h.db(move |db| {
        let live = summary.is_some();
        let mut value = summary.take().unwrap_or_else(|| json!({}));
        let library = db.get("model_profiles_v1", json!({}))?;
        if let Some(status) = startup {
            value["startup"] = status;
        }
        value["online"] = json!(live);
        if value["background_service"] == true {
            value["stop_supported"] = json!(engine::background::stop::matches_runtime(
                &host,
                &db,
                &endpoint,
                &value["runtime_id"],
            ));
        }
        value["has_profiles"] = json!(library["items"].as_array().is_some_and(|a| !a.is_empty()));
        value["has_saved_profile"] = json!(
            !library["default"].is_null()
                || !db.get("setup_last_ready", Value::Null)?["choice"].is_null()
        );
        let ready = db.get("setup_last_ready", Value::Null)?;
        if value["background_service"] == true {
            value["restart_supported"] = json!(
                value["stop_supported"] == true
                    && engine::background::restart_reviewed(&db, &ready)
            );
        }
        let can_switch = owned.as_deref().is_some_and(|id| {
            value["runtime_id"] == id && engine::switching::identifies(&ready, id)
        });
        value["can_switch"] = json!(can_switch);
        if can_switch {
            value["profile_id"] = ready["profile_id"].clone();
            value["profile_name"] = library["items"]
                .as_array()
                .and_then(|items| items.iter().find(|i| i["id"] == ready["profile_id"]))
                .map(|i| i["name"].clone())
                .unwrap_or_else(|| ready["name"].clone());
        }
        ok(value)
    })
    .await
}
pub async fn handle(h: Arc<Host>, req: Request) -> Reply {
    let e = h.upstream.read().unwrap().clone();
    let route = req.uri().path().to_owned();
    if route == "/bot/frame" || route == "/api/bot" || route.starts_with("/api/bot/") {
        return work::handle(h, req).await;
    }
    let method = req.method().clone();
    match (method.as_str(), route.as_str()) {
        ("GET", "/api/setup") => {
            let job = h.engine.job();
            return h
                .db(move |db| engine::profiles::overview(&db, &e.url, job))
                .await;
        }
        ("POST", "/api/setup/review") => {
            let body = read_json(req, 16384).await?;
            let owned = h.engine.owned_id();
            let root = h.root.clone();
            return h
                .db(move |db| {
                    if settings::local_endpoint(&db)? != e.url {
                        return Err(Fault(
                            StatusCode::FORBIDDEN,
                            "Select the local engine first",
                        ));
                    }
                    if body["intent"] == "verify" {
                        return ok(engine::reports::review(&db, &root, owned.as_deref())?);
                    }
                    let mut plan = engine::profiles::review(&db, &root, &body)?;
                    engine::switching::bind_review(&mut plan, owned.as_deref());
                    if owned.is_some() {
                        plan["blocks"].as_array_mut().unwrap().push(json!(
                            "Confirm the switch in Profiles before stopping the active server."
                        ));
                        plan["block_reasons"].as_array_mut().unwrap().push(json!(7));
                    }
                    ok(plan)
                })
                .await;
        }
        ("GET", "/api/settings") => {
            let available = h.updates.available();
            let host = h.clone();
            return h
                .db(move |db| {
                    settings::read(
                        &db,
                        &e.url,
                        available,
                        engine::background::available(&host, &db, &e),
                    )
                })
                .await;
        }
        ("GET", "/api/engine/background") => {
            return engine::background::preference(h, e, None).await
        }
        ("POST", "/api/engine/background") => {
            let body = read_json(req, 1024).await?;
            let enabled = body["enabled"]
                .as_bool()
                .filter(|_| body.as_object().is_some_and(|obj| obj.len() == 1))
                .ok_or_else(|| bad("Expected a background service preference."))?;
            return engine::background::preference(h, e, Some(enabled)).await;
        }
        ("POST", "/api/settings/engine-lts") => {
            let host = h.clone();
            let body = read_json(req, 1024).await?;
            let enabled = body["enabled"]
                .as_bool()
                .filter(|_| body.as_object().unwrap().len() == 1)
                .ok_or_else(|| bad("Expected an engine update preference."))?;
            return h
                .db(move |db| {
                    local_only(&db, &e.url)?;
                    if host.upstream.read().unwrap().url != e.url {
                        return Err(Fault(StatusCode::CONFLICT, "Connection changed"));
                    }
                    host.updates
                        .configure(&db, &host.root, &e.url, Some(enabled))?;
                    ok(engine::updates::status(&db, host.updates.available())?)
                })
                .await;
        }
        ("POST", "/api/rotate-key") => {
            let body = read_json(req, 2048).await?;
            let host = h.clone();
            return h
                .db(move |db| engine::rotate_key(&host, &db, &e, &body))
                .await;
        }
        ("POST", "/api/setup/start") => {
            return engine::setup::start(h, e, read_json(req, 16384).await?).await
        }
        ("GET", "/api/setup/reports") => {
            let job = h.engine.job();
            return h.db(move |db| {
                local_only(&db,&e.url)?;
                ok(json!({"reports":engine::reports::history(&db)?,"running":job["state"]=="running",
                    "progress":job["stage"],"saved":db.get("setup_last_ready",Value::Null)?["choice"].is_object()}))
            }).await;
        }
        ("GET", "/api/setup/job") => return ok(json!({"job":h.engine.job()})),
        ("POST", "/api/setup/pause") => return h.engine.pause(&read_json(req, 1024).await?["id"]),
        ("POST", "/api/setup/folder") => return ok(json!({"folder":library::choose().await?})),
        ("PUT", "/api/playground/session") => {
            let v = read_json(req, 8 * 1024 * 1024).await?;
            if v["endpoint"] != e.url {
                return Err(Fault(StatusCode::CONFLICT, "Endpoint changed"));
            }
            if !valid_session(&v["session"]) {
                return Err(bad("Invalid Playground conversation"));
            }
            return h
                .db(move |mut db| settings::save(&mut db, &format!("playground:{}", e.url), v))
                .await;
        }
        ("GET", "/api/diagnostics") => return diagnostics(&h, &e).await,
        ("POST", "/api/engine/start" | "/api/engine/restart" | "/api/local-server") => {
            let body = read_json(req, 2048).await?;
            let result = engine::action(h, e, &route, body).await;
            return match (route.as_str(), result) {
                ("/api/engine/start", Err(error)) => Ok(engine::startup::response(error, false)),
                ("/api/engine/restart", Err(error)) => Ok(engine::startup::response(error, true)),
                (_, result) => result,
            };
        }
        ("POST", "/api/engine/report-issue") => {
            return engine::startup::report_issue(
                h.desktop_owner && cfg!(target_os = "macos"),
                read_json(req, 128).await?,
                engine::startup::open_form,
            )
            .await;
        }
        ("GET", "/api/local-server") => return local_status(&h, &e).await,
        ("POST", "/api/setup/local") => {
            if read_json(req, 1024).await? != json!({}) {
                return Err(bad("Local setup uses the saved address and key"));
            }
            let host = h.clone();
            return h.db(move |db| upstream::restore_local(&host, e, &db)).await;
        }
        ("POST", "/api/connection") => {
            return upstream::connect(&h, e, read_json(req, 4096).await?).await
        }
        ("POST", "/api/playground/chat/completions") => {
            return upstream::generate(&h, &e, req, "/v1/chat/completions").await
        }
        ("POST", "/api/playground/responses") => {
            return upstream::generate(&h, &e, req, "/v1/responses").await
        }
        (
            "GET",
            "/api/activity" | "/api/traces" | "/api/usage/1" | "/api/usage/7" | "/api/usage/30",
        ) => {
            return ok(e
                .read(&h.client, &route.replacen("/api/", "/nano/", 1))
                .await
                .map_err(|_| unavailable())?)
        }
        ("GET", path)
            if path
                .strip_prefix("/api/traces/req_")
                .is_some_and(|k| hex(k, 32)) =>
        {
            return ok(e
                .read(&h.client, &path.replacen("/api/", "/nano/", 1))
                .await
                .map_err(|_| unavailable())?)
        }
        ("DELETE", "/api/traces") | ("POST", "/api/tracing") | ("POST", "/api/unload") => {
            let call = match route.as_str() {
                "/api/traces" => e.request(&h.client, Method::DELETE, "/nano/traces"),
                "/api/tracing" => e
                    .request(&h.client, Method::PUT, "/nano/tracing")
                    .json(&read_json(req, 1024).await?),
                _ => {
                    let url = e.url.clone();
                    h.db(move |db| {
                        local_only(&db, &url)?;
                        ok(Value::Null)
                    })
                    .await?;
                    e.request(&h.client, Method::POST, "/evoninfer/unload")
                        .json(&json!({}))
                }
            };
            let r = call.send().await.map_err(|_| unavailable())?;
            if route == "/api/unload" && r.status() == StatusCode::CONFLICT {
                return Err(Fault(
                    StatusCode::CONFLICT,
                    "Wait for active calls to finish.",
                ));
            }
            if !r.status().is_success() {
                return Err(unavailable());
            }
            return ok(upstream::bounded(r).await.map_err(|_| unavailable())?);
        }
        _ => {}
    }
    let limit = match route.as_str() {
        "/api/setup/profiles" => 16384,
        "/api/datasets" => 512 * 1024,
        "/api/settings" | "/api/setup/selfcheck" => 8192,
        "/api/keys" => 2048,
        _ => 1024,
    };
    let body = if method == Method::POST && route != "/api/local-key" {
        read_json(req, limit).await?
    } else {
        Value::Null
    };
    let root = h.root.clone();
    h.db(move |db| storage(db, e, root, method, route, body))
        .await
}
fn valid_session(v: &Value) -> bool {
    fn fields(v: &Value, keys: &[&str]) -> bool {
        v.as_object()
            .is_some_and(|obj| obj.keys().all(|k| keys.contains(&k.as_str())))
    }
    let o = &v["options"];
    fields(v, &["user", "turns", "options"])
        && v["user"]
            .as_str()
            .and_then(|s| s.strip_prefix("studio-"))
            .is_some_and(|s| {
                s.len() == 36
                    && s.bytes()
                        .all(|b| b == b'-' || b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            })
        && fields(
            o,
            &[
                "endpoint",
                "system",
                "model",
                "limit",
                "effort",
                "stream",
                "trace",
                "format",
                "outputSchema",
                "agent",
            ],
        )
        && o.get("outputSchema").is_none_or(Value::is_string)
        && v["turns"].as_array().is_some_and(|a| {
            a.iter().all(|t| {
                let m = &t["input"];
                fields(
                    t,
                    &[
                        "seq",
                        "input",
                        "prompt",
                        "text",
                        "calls",
                        "state",
                        "error",
                        "committed",
                        "usage",
                        "finish",
                        "elapsed",
                    ],
                ) && t["seq"].as_u64().is_some_and(|n| n > 0)
                    && t["text"].is_string()
                    && t["committed"].is_boolean()
                    && matches!(
                        t["state"].as_str(),
                        Some("Complete" | "Length limit" | "Failed" | "Stopped" | "Interrupted")
                    )
                    && (m.is_null()
                        || fields(m, &["role", "content", "name", "tool_call_id"])
                            && matches!(m["role"].as_str(), Some("user" | "tool"))
                            && m["content"].is_string())
                    && t["calls"].as_array().is_some_and(|a| {
                        a.iter().all(|c| {
                            c["id"].is_string()
                                && c["function"]["name"].is_string()
                                && c["function"]["arguments"].is_string()
                        })
                    })
            })
        })
}
fn storage(
    mut db: Store,
    e: Endpoint,
    root: PathBuf,
    method: Method,
    route: String,
    body: Value,
) -> Reply {
    let url = e.url;
    if route == "/api/setup/profiles" {
        return engine::profiles::handle(&mut db, &root, &url, &method, &route, &body);
    }
    match (method.as_str(), route.as_str()) {
        ("POST", "/api/setup/reports" | "/api/setup/selfcheck") => {
            local_only(&db, &url)?;
            let proposed = if route == "/api/setup/reports" {
                if body != json!({}) {
                    return Err(bad("Use Model setup to review custom choices."));
                }
                None
            } else {
                Some(body)
            };
            engine::reports::preflight(&db, &root, proposed)
        }
        ("GET", "/api/workspace") => ok(
            json!({"url":url,"datasets":datasets::catalog(&db)?,"runs":db.rows("SELECT body FROM runs ORDER BY seq DESC LIMIT 100")?,"allow_code":false,"code_available":false,"version":env!("CARGO_PKG_VERSION"),"build":null}),
        ),
        ("POST", "/api/settings") => settings::save(&mut db, "engine_preferences", body),
        (
            "POST",
            "/api/settings/tone"
            | "/api/settings/mode"
            | "/api/settings/material"
            | "/api/settings/workspace-guide",
        ) => settings::appearance(&db, &route, body),
        ("GET", "/api/playground/session") => {
            let mut data = db.get(
                &format!("playground:{url}"),
                json!({"revision":0,"session":null}),
            )?;
            data["endpoint"] = json!(url);
            ok(data)
        }
        ("GET", "/api/keys") => {
            local_only(&db, &url)?;
            ok(json!({"items":db.keys()?}))
        }
        ("POST", "/api/keys") => {
            local_only(&db, &url)?;
            ok(db
                .issue(body["name"].as_str().unwrap_or_default())
                .map_err(|_| bad("Invalid key name or key limit reached"))?)
        }
        ("DELETE", p) if p.strip_prefix("/api/keys/").is_some_and(|s| hex(s, 16)) => {
            local_only(&db, &url)?;
            if !db.revoke(&p[10..])? {
                return Err(Fault(StatusCode::NOT_FOUND, "Unknown key"));
            }
            ok(json!({"revoked":true}))
        }
        ("POST", "/api/local-key") => {
            local_only(&db, &url)?;
            let key = if env::var("EVONINFER_API_URL").is_ok_and(|v| !upstream::local(&v)) {
                state::secret(&root, "api.key")?
            } else {
                e.key
            };
            ok(json!({"key":key}))
        }
        ("POST", "/api/datasets") => datasets::add(&db, body),
        ("GET" | "DELETE", p) if p.starts_with("/api/datasets/") => {
            datasets::item(&db, &p[14..], method == Method::DELETE)
        }
        ("GET", p) if p.strip_prefix("/api/runs/").is_some_and(|s| hex(s, 16)) => {
            let data: String =
                db.0.query_row("SELECT body FROM runs WHERE id=?", [&p[10..]], |r| r.get(0))
                    .optional()
                    .map_err(anyhow::Error::from)?
                    .ok_or(Fault(StatusCode::NOT_FOUND, "Unknown run"))?;
            ok(serde_json::from_str(&data).map_err(anyhow::Error::from)?)
        }
        _ => Err(Fault(StatusCode::NOT_FOUND, "Unknown console endpoint")),
    }
}

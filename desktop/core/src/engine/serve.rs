//! Foreground, authenticated loopback API for a preinstalled LTS package.
use super::*;
use startup::Phase;
use std::{collections::HashSet, future::IntoFuture};
use tokio::signal::unix::{signal, Signal, SignalKind};

struct Options {
    port: u16,
    path: PathBuf,
    profile: Value,
}

fn parse(mut args: impl Iterator<Item = String>, ram: u64) -> Result<Options> {
    let mut profile = settings::defaults(&Value::Null);
    let mut seen = HashSet::new();
    let mut path = None;
    while let Some(flag) = args.next() {
        ensure!(
            seen.insert(flag.clone()),
            Phase::configuration("Duplicate serve option")
        );
        if flag == "--no-draft" {
            continue;
        }
        let value = args
            .next()
            .context(Phase::configuration("Missing serve option value"))?;
        match flag.as_str() {
            "--gguf" => path = Some(PathBuf::from(value)),
            "--gguf-release" => ensure!(
                value == RELEASE,
                Phase::configuration("Unsupported IQ1 release")
            ),
            "--effort" => profile["effort"] = json!(value),
            "--port" | "--context" | "--slots" | "--max-tokens" | "--total-mib"
            | "--idle-seconds" => {
                let field = flag[2..].replace('-', "_");
                profile[field] = json!(value
                    .parse::<u64>()
                    .context(Phase::configuration("Expected an integer"))?);
            }
            _ => anyhow::bail!(Phase::configuration("Unsupported serve option")),
        }
    }
    let path = path.context(Phase::configuration(
        "Specify --gguf with the installed IQ1 release directory",
    ))?;
    ensure!(
        seen.contains("--gguf-release")
            && path.is_absolute()
            && path.file_name().is_some_and(|n| n == RELEASE),
        Phase::configuration(
            "Specify the matching --gguf-release and absolute IQ1 release directory"
        )
    );
    ensure!(
        settings::validate(&profile),
        Phase::configuration("Invalid server settings")
    );
    let profile = lts_profile(profile, ram).map_err(|e| {
        let reason = if e.1 == startup::BUDGET {
            Phase::LIMIT
        } else {
            Phase::configuration(e.1)
        };
        anyhow::anyhow!(reason)
    })?;
    Ok(Options {
        port: profile["port"].as_u64().unwrap() as u16,
        path,
        profile,
    })
}

pub(crate) async fn run(args: impl Iterator<Item = String>) -> std::process::ExitCode {
    match start(args).await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}", Phase::receipt(&error));
            std::process::ExitCode::FAILURE
        }
    }
}

async fn start(args: impl Iterator<Item = String>) -> Result<()> {
    serve(parse(args, settings::physical_bytes())?, Value::Null).await
}

pub(super) async fn login(path: PathBuf, mut profile: Value, trial: Value) -> Result<()> {
    profile["background_service"] = json!(true);
    serve(
        Options {
            port: profile["port"]
                .as_u64()
                .context("Missing port")?
                .try_into()?,
            path,
            profile,
        },
        trial,
    )
    .await
}

async fn serve(options: Options, trial: Value) -> Result<()> {
    ensure!(
        env::var_os("EVONINFER_API_URL").is_none(),
        Phase::configuration("Cannot serve a remote endpoint")
    );
    let root = state::home()?;
    let owner = match env::var("EVONINFER_API_KEY") {
        Ok(key) => key,
        Err(env::VarError::NotPresent) => state::secret(&root, "api.key").context(Phase::KEY)?,
        Err(_) => anyhow::bail!(Phase::KEY),
    };
    ensure!(
        state::valid_secret(&owner) && !owner.starts_with("evk_"),
        Phase::KEY
    );
    Store::open(&root)?;
    let mut binding = service::Binding::new(root, owner, options.port);
    binding.trial = trial;
    let manager = Arc::new(Manager::default());
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let prepare = worker::Prepared::prepare(&binding.root, options.path, Some(manager.clone()));
    let work = run_bound(&binding, options.profile, &manager, prepare);
    tokio::pin!(work);
    tokio::select! {
        result=&mut work=>return result,
        _=terminate.recv()=>{},
        _=interrupt.recv()=>{},
    }
    manager.interrupt();
    work.await
}

pub(super) async fn run_bound(
    binding: &service::Binding,
    profile: Value,
    manager: &Manager,
    prepare: impl std::future::Future<Output = Result<worker::Prepared>>,
) -> Result<()> {
    let login = profile["background_service"] == true;
    let work = async {
        if manager.interrupted() {
            return Ok(());
        }
        let mut trial = background::trial::connect(binding)
            .await
            .context(Phase::STATE)?;
        let client = upstream::client()?;
        let socket = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, binding.port))
            .await
            .map_err(|err| {
                let phase = if err.kind() == std::io::ErrorKind::AddrInUse {
                    Phase::PORT
                } else {
                    Phase::STATE
                };
                anyhow::Error::new(err).context(phase)
            })?;

        let children = signal(SignalKind::child())?;
        let verified = background::trial::while_connected(&mut trial, manager, prepare).await;
        if manager.interrupted() {
            return Ok(());
        }
        let prepared = verified.context(Phase::VERIFY)?;
        let launched = background::trial::while_connected(
            &mut trial,
            manager,
            prepared.launch(&client, &profile, Some(manager)),
        )
        .await;
        let worker = match launched {
            Err(err) if manager.interrupted() && !err.is::<worker::Unreaped>() => return Ok(()),
            other => other.map_err(|err| {
                if err.is::<worker::Unreaped>() {
                    err.context(Phase::CLEANUP)
                } else if err.is::<Phase>() {
                    err
                } else {
                    err.context(Phase::LAUNCH)
                }
            })?,
        };
        let service = Service::bound(binding, client.clone(), profile, worker, false);
        if let Some(channel) = trial {
            let outcome = tokio::select! {
                result=background::trial::verify(channel,manager,&client,&service,&prepared)=>result,
                _=manager.cancelled()=>Err(anyhow::anyhow!(Phase::CANCEL))
            };
            if let Err(error) = outcome {
                service.close().await.context(Phase::CLEANUP)?;
                // A rejected trial never enters listen(). Record this reader's
                // cleanup only after its child has actually been reaped.
                if login && binding.trial["approved"]["switch_runtime"].is_string() {
                    Store::open(&binding.root)?.set("background_drained", &json!(binding.id))?;
                }
                return Err(error.context(Phase::VERIFY));
            }
        }
        listen(socket, service, manager, children)
            .await
            .context(Phase::RUNTIME)
    };
    if login {
        background::stop::supervise(binding, manager, work).await
    } else {
        work.await
    }
}

pub(super) async fn listen(
    socket: TcpListener,
    service: Arc<Service>,
    manager: &Manager,
    mut children: Signal,
) -> Result<()> {
    let result = tokio::select! {
        biased;
        _ = manager.cancelled() => Ok(()),
        result = axum::serve(socket, service.router()).into_future() => result.map_err(anyhow::Error::from),
        _ = async {
            loop {
                let mut worker = service.worker.lock().await;
                if !worker.available() && !worker.guard.blocked() {break;}
                drop(worker);
                children.recv().await;
            }
        } => Err(anyhow::anyhow!("The private LTS worker exited")),
    };
    service.close().await?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    const OPTIONS: &str = "--port 28431 --gguf /tmp/models/iq1-research-v1 --gguf-release iq1-research-v1 --context 16384 --slots 1 --total-mib 12288 --no-draft --max-tokens 4096 --effort low";
    fn options(s: &str) -> Result<Options> {
        parse(s.split_whitespace().map(str::to_owned), 16 << 30)
    }

    #[test]
    fn only_supported_local_profile() {
        let opts = options(OPTIONS).unwrap();
        assert_eq!(opts.port, 28431);
        assert_eq!(opts.profile["context"], 16384);
        assert_eq!(opts.profile["max_tokens"], 4096);
        assert_eq!(opts.profile["weight_release"], RELEASE);
        assert_eq!(opts.profile["ttft_presets"], json!(["evonwork"]));
        assert_eq!(opts.profile["dflash"], false);
        assert_eq!(opts.profile["idle_seconds"], 900);
        assert_eq!(
            options(&format!("{OPTIONS} --idle-seconds 0"))
                .unwrap()
                .profile["idle_seconds"],
            0
        );
        assert!(options(&format!("{OPTIONS} --idle-seconds 86401")).is_err());
        for (from, to) in [
            ("--no-draft", "--draft"),
            ("--no-draft", "--host 0.0.0.0"),
            ("--no-draft", "--port 1"),
            ("--gguf-release iq1-research-v1", ""),
            ("--gguf-release iq1-research-v1", "--gguf-release other"),
            ("/tmp/models", "relative"),
            ("models/iq1-research-v1", "models/other"),
            ("--slots 1", "--slots 2"),
            ("16384", "65537"),
            ("4096", "16384"),
            ("12288", "12289"),
            ("12288", "12287"),
            ("28431", "65536"),
            ("28431", "0"),
            ("low", "unknown"),
        ] {
            assert!(
                options(&OPTIONS.replace(from, to)).is_err(),
                "{from} -> {to}"
            );
        }
    }

    #[tokio::test]
    async fn worker_exit_releases_listener() {
        let temp = tempfile::tempdir().unwrap();
        let socket = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let addr = socket.local_addr().unwrap();
        let api = Endpoint::new(upstream::LOCAL, token::<32>()).unwrap();
        let service = Service::build(
            temp.path().canonicalize().unwrap(),
            upstream::client().unwrap(),
            options(OPTIONS).unwrap().profile,
            worker::fixture(api).await,
            token::<32>(),
            addr.port(),
            false,
        );
        let children = signal(SignalKind::child()).unwrap();
        let s = service.clone();
        let task =
            tokio::spawn(async move { listen(socket, s, &Manager::default(), children).await });
        service.worker.lock().await.close().await.unwrap();
        let error = tokio::time::timeout(Duration::from_secs(3), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap_err();
        assert_eq!(error.to_string(), "The private LTS worker exited");
        assert!(TcpListener::bind(addr).await.is_ok());
    }

    #[tokio::test]
    async fn foreground_gateway() {
        let temp = tempfile::tempdir().unwrap();
        let socket = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let addr = socket.local_addr().unwrap();
        let port = addr.port();
        let opts = options(&OPTIONS.replace("28431", &port.to_string())).unwrap();
        let client = upstream::client().unwrap();
        let owner = Endpoint::new(&format!("http://{addr}/v1"), token::<32>()).unwrap();
        let mock = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let api = Endpoint::new(
            &format!("http://{}/v1", mock.local_addr().unwrap()),
            token::<32>(),
        )
        .unwrap();
        let private = api.key.clone();
        let router = Router::new().route("/v1/chat/completions",axum::routing::post(move |headers: HeaderMap,Json(body):Json<Value>|async move {
            assert!(bearer(&headers,&private));
            assert_eq!(body["model"],MODEL);
            assert_eq!(body["messages"][0]["content"],"check");
            ([("content-type","text/event-stream")],"data: {\"choices\":[{\"delta\":{\"content\":\"checked\"}}]}\n\ndata: [DONE]\n\n")
        }));
        let mock = tokio::spawn(axum::serve(mock, router).into_future());
        let service = Service::build(
            temp.path().canonicalize().unwrap(),
            client.clone(),
            opts.profile,
            worker::fixture(api).await,
            owner.key.clone(),
            port,
            false,
        );
        let manager = Arc::new(Manager::default());
        let control = manager.clone();
        let s = service.clone();
        let children = signal(SignalKind::child()).unwrap();
        let task = tokio::spawn(async move { listen(socket, s, &control, children).await });
        let denied = Endpoint::new(&owner.url, token::<32>())
            .unwrap()
            .request(&client, Method::GET, "/v1/models")
            .send()
            .await
            .unwrap();
        assert_eq!(denied.status(), 401);
        assert_eq!(
            owner.read(&client, "/v1/models").await.unwrap()["data"][0]["context_length"],
            16384
        );
        for path in ["/nano/diagnostics", "/nano/service-summary"] {
            let info = owner.read(&client, path).await.unwrap();
            assert_eq!(info["stop_supported"], false);
            if path == "/nano/diagnostics" {
                assert_eq!(info["restart_supported"], false);
                assert_eq!(info["memory_guard"]["limit_bytes"], 12u64 << 30);
                assert_eq!(info["memory_guard"]["blocked"], false);
                assert!(info["memory_guard"]["peak_bytes"]
                    .as_u64()
                    .is_some_and(|n| n > 0));
            }
        }
        let answer = owner
            .request(&client, Method::POST, "/v1/chat/completions")
            .json(&json!({"messages":[{"role":"user","content":"check"}],"stream":true}))
            .send()
            .await
            .unwrap();
        assert_eq!(answer.status(), 200);
        assert_eq!(
            answer.text().await.unwrap(),
            "data: {\"choices\":[{\"delta\":{\"content\":\"checked\"}}]}\n\ndata: [DONE]\n\n"
        );
        manager.shutdown().await;
        tokio::time::timeout(Duration::from_secs(7), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert!(!service.worker.lock().await.alive());
        assert!(TcpListener::bind(addr).await.is_ok());
        mock.abort();
    }
}

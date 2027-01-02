//! Per-worker accounting. IQ1 maps the expert shard, so resident pages and
//! the footprint plus the mapping are alternative charges, never additive.
use crate::*;

pub(super) const PERIOD: Duration = Duration::from_millis(250);
pub(super) const LIMIT: u64 = 12 << 30;
const OVER: &str = "Engine memory budget exceeded. Free memory and restart the engine.";
const UNKNOWN: &str = "Cannot measure engine memory. Wait for the worker to settle and retry.";
const PRESSURE: &str = "Memory pressure is critical. Free memory and retry.";

#[derive(Clone, Copy, Default)]
struct Usage {
    footprint: u64,
    resident: u64,
}

#[cfg(target_os = "macos")]
fn usage(pid: u32) -> Option<Usage> {
    let mut data = std::mem::MaybeUninit::<libc::rusage_info_v4>::uninit();
    // The ABI version selects the exact size of the caller-owned buffer.
    let rc = unsafe {
        libc::proc_pid_rusage(pid as i32, libc::RUSAGE_INFO_V4, data.as_mut_ptr().cast())
    };
    if rc != 0 {
        return None;
    }
    // Successful proc_pid_rusage initialized the v4 fields.
    let data = unsafe { data.assume_init() };
    Some(Usage {
        footprint: data.ri_phys_footprint,
        resident: data.ri_resident_size,
    })
}

#[cfg(target_os = "macos")]
pub(crate) fn resident(pid: u32) -> Option<u64> {
    usage(pid).map(|sample| sample.resident)
}

#[cfg(target_os = "macos")]
fn critical() -> bool {
    let mut level = 0i32;
    let mut size = std::mem::size_of_val(&level);
    // Read one integer. No write input is supplied to sysctl.
    let rc = unsafe {
        libc::sysctlbyname(
            c"kern.memorystatus_vm_pressure_level".as_ptr(),
            (&mut level as *mut i32).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    rc == 0 && level == 4
}

fn sample(pid: Option<u32>) -> Option<Usage> {
    #[cfg(target_os = "macos")]
    {
        let host = usage(std::process::id())?;
        let worker = match pid {
            Some(pid) => usage(pid)?,
            None => Usage::default(),
        };
        Some(Usage {
            footprint: host.footprint.checked_add(worker.footprint)?,
            resident: host.resident.checked_add(worker.resident)?,
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = pid;
        None
    }
}

pub(super) struct Guard {
    mapped: u64,
    last: Option<u64>,
    peak: Option<u64>,
    footprint: u64,
    resident: u64,
    #[cfg(test)]
    reading: Option<Option<Usage>>,
}

impl Guard {
    pub fn new(mapped: u64) -> Self {
        Self {
            mapped,
            last: None,
            peak: None,
            footprint: 0,
            resident: 0,
            #[cfg(test)]
            reading: None,
        }
    }
    #[cfg(test)]
    pub fn fixture() -> Self {
        let mut guard = Self::new(0);
        guard.reading = Some(Some(Usage {
            footprint: 1024,
            resident: 2048,
        }));
        guard
    }
    pub fn peak(&self) -> Option<u64> {
        self.peak
    }
    pub fn blocked(&self) -> bool {
        self.peak.is_some_and(|n| n > LIMIT)
    }
    pub fn snapshot(&self) -> Value {
        json!({"limit_bytes":LIMIT,"accounted_bytes":self.last,"peak_bytes":self.peak,
            "peak_resident_bytes":self.peak.map(|_| self.resident),
            "peak_footprint_bytes":self.peak.map(|_| self.footprint),
            "blocked":self.blocked()})
    }
    pub fn check(&mut self, pid: Option<u32>) -> Result<(), Fault> {
        #[cfg(test)]
        if let Some(reading) = self.reading {
            return self.observe(reading, false);
        }
        #[cfg(target_os = "macos")]
        let pressure = critical();
        #[cfg(not(target_os = "macos"))]
        let pressure = false;
        self.observe(sample(pid), pressure)
    }
    fn observe(&mut self, reading: Option<Usage>, pressure: bool) -> Result<(), Fault> {
        let reject = |why| Fault(StatusCode::SERVICE_UNAVAILABLE, why);
        if self.blocked() {
            return Err(reject(OVER));
        }
        self.last = None;
        let usage = reading.ok_or_else(|| reject(UNKNOWN))?;
        let charge = usage
            .footprint
            .checked_add(self.mapped)
            .ok_or_else(|| reject(UNKNOWN))?
            .max(usage.resident);
        self.last = Some(charge);
        self.peak = Some(self.peak.unwrap_or(0).max(charge));
        self.footprint = self.footprint.max(usage.footprint);
        self.resident = self.resident.max(usage.resident);
        if self.blocked() {
            return Err(reject(OVER));
        }
        if pressure {
            return Err(reject(PRESSURE));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{worker, Service};
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::time::timeout;
    use upstream::Endpoint;

    fn reading(footprint: u64, resident: u64) -> Option<Usage> {
        Some(Usage {
            footprint,
            resident,
        })
    }

    #[test]
    fn mapping_is_charged_once_and_failure_never_fakes_a_sample() {
        let mut guard = Guard::new(100);
        assert!(guard.snapshot()["peak_bytes"].is_null());
        guard.observe(reading(20, 80), false).unwrap();
        assert_eq!(guard.last, Some(120));
        guard.observe(reading(10, 150), false).unwrap();
        assert_eq!(guard.last, Some(150));
        for invalid in [None, reading(u64::MAX, 0)] {
            assert_eq!(guard.observe(invalid, false).unwrap_err().1, UNKNOWN);
            assert_eq!(
                guard.snapshot(),
                json!({"limit_bytes":12884901888u64,
                "accounted_bytes":null,"peak_bytes":150,"peak_footprint_bytes":20,
                "peak_resident_bytes":150,"blocked":false})
            );
        }
        assert_eq!(
            guard.observe(reading(10, 40), true).unwrap_err().1,
            PRESSURE
        );
        guard.observe(reading(12_884_901_788, 50), false).unwrap();
        assert_eq!(guard.last, Some(12_884_901_888));
        assert_eq!(
            guard
                .observe(reading(12_884_901_789, 50), false)
                .unwrap_err()
                .1,
            OVER
        );
        assert_eq!(guard.observe(reading(1, 1), false).unwrap_err().1, OVER);
        assert_eq!(guard.snapshot()["peak_bytes"], 12_884_901_889u64);
    }

    #[tokio::test]
    async fn queued_calls_recheck_budget_and_overrun_preserves_diagnostics() {
        let home = tempfile::tempdir().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let private = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let endpoint = |socket: &TcpListener| {
            Endpoint::new(
                &format!("http://{}/v1", socket.local_addr().unwrap()),
                token::<32>(),
            )
            .unwrap()
        };
        let api = endpoint(&private);
        let router = Router::new().fallback(move || async move {
            count.fetch_add(1, Ordering::SeqCst);
            Json(json!({"choices":[{"message":{"role":"assistant","content":"visible"}}]}))
        });
        let mock = tokio::spawn(async move { axum::serve(private, router).await.unwrap() });
        let socket = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let owner = endpoint(&socket);
        let client = upstream::client().unwrap();
        let service = Service::build(
            home.path().canonicalize().unwrap(),
            client.clone(),
            settings::defaults(&Value::Null),
            worker::fixture(api).await,
            owner.key.clone(),
            socket.local_addr().unwrap().port(),
            false,
        );
        let router = service.router();
        let server = tokio::spawn(async move { axum::serve(socket, router).await.unwrap() });
        let request = || {
            owner
                .request(&client, Method::POST, "/v1/chat/completions")
                .json(&json!({"messages":[{"role":"user","content":"hello"}]}))
                .send()
        };
        let permit = service.gate.register(false).unwrap().enter().await;
        let queued = tokio::spawn(request());
        timeout(Duration::from_secs(2), async {
            while service.gate.stats()["queued_requests"] != 1 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        service.worker.lock().await.guard.reading = Some(None);
        drop(permit);
        let reject = queued.await.unwrap().unwrap();
        assert_eq!(reject.status(), 503);
        assert!(reject.text().await.unwrap().contains(UNKNOWN));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        service.worker.lock().await.guard.reading = Some(reading(1024, 2048));
        let ok = request().await.unwrap();
        assert_eq!(ok.status(), 200);
        assert_eq!(
            upstream::bounded(ok).await.unwrap()["choices"][0]["message"]["content"],
            "visible"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        // No request is needed to trip the watchdog. Hold an active permit.
        let active = service.gate.register(false).unwrap().enter().await;
        service.worker.lock().await.guard.reading = Some(reading(30, 12_884_901_889));
        timeout(Duration::from_secs(3), async {
            while service.worker.lock().await.alive() {
                tokio::time::sleep(Duration::from_millis(15)).await;
            }
        })
        .await
        .unwrap();
        drop(active);
        let info = owner.read(&client, "/nano/diagnostics").await.unwrap();
        eprintln!("synthetic_guard={}", info["memory_guard"]);
        assert_eq!(info["online"], false);
        assert_eq!(
            info["memory_guard"],
            json!({"limit_bytes":12884901888u64,
            "accounted_bytes":null,"peak_bytes":12884901889u64,
            "peak_footprint_bytes":1024,"peak_resident_bytes":12884901889u64,
            "blocked":true,"last_unload":"memory_budget"})
        );
        let failed = request().await.unwrap();
        assert_eq!(failed.status(), 503);
        assert!(failed.text().await.unwrap().contains(OVER));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(service.gate.stats()["active_requests"], 0);
        mock.abort();
        server.abort();
    }
}

//! Reviewed LTS boundary. Only public metadata and aggregate counters cross it.
use crate::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::signature::{UnparsedPublicKey, ECDSA_P256_SHA256_ASN1};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

pub const TAG: &str = "v0.1.41-lts";
pub const CONTRACT: &str = "evonwork-v1";
pub const MODEL: &str = "qwen4-35b-a3b";
pub const RELEASE: &str = "iq1-research-v1";
pub const BINARY: &str = "evonmaxinfer-server";
pub const BINARY_SHA: &str = "cafc7708305e97d721abafa221a8fad18c31f80db0cb3d64b12cb01de420dc75";
const MANIFEST_SHA: &str = "f899560613cf61896800b42167a3e7a4b43e440f25ca86db48ad635e1f74ef1d";
const CATALOG_SHA: &str = "81241a8071f40264628d333f9688b225d8a9c74be278e615345b206f792201ee";
const CATALOG: &[u8] = include_bytes!("../../../../src/evoninfer/data/weights-catalog.json");
const PUBLIC: &str = include_str!("../../../../src/evoninfer/data/weights-public.pem");
const BASE: &str = "evonwork-desktop-standard-40-low";
const SESSION: &str = "evonwork-desktop-standard-40-session-low";

fn signature(doc: &Value) -> Result<()> {
    let der = STANDARD.decode(
        PUBLIC
            .lines()
            .filter(|s| !s.starts_with('-'))
            .collect::<String>(),
    )?;
    // The embedded SubjectPublicKeyInfo contains one uncompressed P-256 point.
    ensure!(der.len() == 91 && der[26] == 4, "Invalid catalog key");
    let mut signed = doc["catalog"].clone();
    signed.sort_all_objects();
    let sig = STANDARD.decode(doc["signature"].as_str().context("Missing signature")?)?;
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, &der[26..])
        .verify(&serde_json::to_vec(&signed)?, &sig)
        .map_err(|_| anyhow::anyhow!("Invalid catalog signature"))
}
#[derive(Clone)]
pub struct Package {
    pub entry: Value,
    pub files: Vec<(String, u64, String)>,
    pub marker: Vec<u8>,
    manifest: Value,
}
impl Package {
    pub fn load() -> Result<Self> {
        ensure!(
            state::hex(&Sha256::digest(CATALOG)) == CATALOG_SHA,
            "Unreviewed catalog"
        );
        let doc: Value = serde_json::from_slice(CATALOG)?;
        signature(&doc)?;
        let catalog = &doc["catalog"];
        let item = &catalog["weights"][0];
        ensure!(
            catalog["schema"] == 1
                && catalog["weights"].as_array().is_some_and(|w| w.len() == 1)
                && item["id"] == RELEASE
                && item["reader"] == "iq1-ple-v1"
                && item["minimum_build"].as_u64().is_some_and(|n| n <= 21),
            "Invalid LTS package"
        );
        let shard =
            |f: &Value| json!({"filename":f["file"],"bytes":f["bytes"],"sha256":f["sha256"]});
        let mut files = vec![];
        for i in 0..2 {
            let f = &item["files"][i];
            let name = format!("evon-0000{}-of-00002.gguf", i + 1);
            ensure!(f["file"] == name, "Invalid IQ1 shard order");
            files.push((
                name,
                f["bytes"].as_u64().context("Invalid size")?,
                f["sha256"].as_str().context("Invalid hash")?.to_owned(),
            ));
        }
        let manifest = json!({"schema_version":1,"package_id":RELEASE,"display_name":"MemoryLake-Agent-IQ1",
            "reader":item["reader"],"license":"Apache-2.0","repository":"flyinweb/evoninfer-weights",
            "mirror_repository":"memorylake-ai/evoninfer-weights","revision":item["revision"],
            "total_shard_bytes":files[0].1+files[1].1,"shards":[shard(&item["files"][0]),shard(&item["files"][1])],
            "optional_deltas":[shard(&item["delta"])]});
        let mut marker = json!({"format":"evon-iq1-import-v1","destination":RELEASE,
            "base":[9752076384u64,"4356054864a5999aabbf931e13198f0c05bc3e9a65f95ab625caa412a2ce25ee"],
            "expert":[files[0].1,files[0].2],"ngram":[files[1].1,files[1].2],
            "delta":[item["delta"]["bytes"],item["delta"]["sha256"]]});
        marker.sort_all_objects();
        Ok(Self {
            files,
            entry: item.clone(),
            marker: serde_json::to_vec(&marker)?,
            manifest,
        })
    }
    pub fn verify(&self, live: &Value) -> Result<()> {
        ensure!(
            live == &self.manifest,
            "Engine weights differ from the signed catalog"
        );
        Ok(())
    }
}

pub fn health(health: &Value) -> Result<()> {
    let version = TAG.trim_start_matches('v').trim_end_matches("-lts");
    ensure!(
        health["status"] == "ok"
            && health["model"] == MODEL
            && health["version"] == version
            && health["contract_version"] == CONTRACT
            && health["release_channel"] == "lts"
            && health["backend"] == "native-metal"
            && health["active_core_limit_gib"] == 12
            && health["concurrency"]["max_concurrent"] == 1
            && health["request_provenance"]["enabled"] == true
            && health["weights_manifest"]["manifest_sha256"] == MANIFEST_SHA
            && health["weights_manifest"]["package_id"] == RELEASE
            && ["lts", "auth_enabled", "native_tool_calling"]
                .iter()
                .all(|k| health[*k] == true)
            && [
                "enabled",
                "json_object",
                "json_schema",
                "constrained_decoding",
                "independent_verifier"
            ]
            .iter()
            .all(|k| health["structured_output"][*k] == true),
        "Unexpected engine capabilities"
    );
    Ok(())
}

pub fn presets(s: &Value, disk: u64) -> Result<()> {
    let ids = s["cartridge_ids"].as_array().context("Missing presets")?;
    let unique: HashSet<_> = ids
        .iter()
        .filter_map(Value::as_str)
        .filter(|id| !id.is_empty())
        .collect();
    let digest = Sha256::digest(include_bytes!(
        "../../../../src/evoninfer/data/work-standard.json"
    ));
    ensure!(
        s["warmup_ready"] == true
            && s["enabled"] == true
            && s["effective_slots"] == 1
            && s["registered_adapters"] == json!(["evonwork"])
            && s["max_ssd_bytes"] == disk << 20
            && ids.len() == 11
            && unique.len() == 11
            && s["configured_cartridges"] == 11
            && unique.contains(BASE)
            && unique.contains(SESSION)
            && s["cartridge_fixture_sha256"][BASE] == state::hex(&digest)
            && ["pinned_cartridges", "nvme_entries"]
                .iter()
                .all(|k| s[*k].as_u64().is_some_and(|n| n >= 10)),
        "Incomplete EvonWork warmup"
    );
    Ok(())
}

pub fn counters(s: &Value) -> Value {
    let mut sample = json!({"sampled_at":state::now(),"enabled":true});
    for field in [
        "configured_cartridges",
        "pinned_cartridges",
        "nvme_entries",
        "nvme_bytes",
        "max_ssd_bytes",
        "cache_hits_total",
        "cached_tokens_total",
        "startup_warmup_ms",
    ] {
        if s[field].as_u64().is_some_and(|n| n < 1 << 53)
            || (field == "startup_warmup_ms"
                && s[field]
                    .as_f64()
                    .is_some_and(|n| (0.0..(1u64 << 53) as f64).contains(&n)))
        {
            sample[field] = s[field].clone()
        }
    }
    sample
}

pub fn check_manifest_file(raw: &[u8]) -> Result<()> {
    ensure!(
        state::hex(&Sha256::digest(raw)) == MANIFEST_SHA,
        "Unreviewed packaged weights"
    );
    Package::load()?.verify(&serde_json::from_slice(raw)?)
}

#[cfg(test)]
pub(super) fn fixtures() -> (Value, Value, Value) {
    let health = json!({"status":"ok","model":MODEL,"version":"0.1.41","contract_version":CONTRACT,"release_channel":"lts",
        "backend":"native-metal","active_core_limit_gib":12,"concurrency":{"max_concurrent":1},"lts":true,"auth_enabled":true,
        "native_tool_calling":true,"request_provenance":{"enabled":true},"weights_manifest":{"manifest_sha256":MANIFEST_SHA,"package_id":RELEASE},
        "structured_output":{"enabled":true,"json_object":true,"json_schema":true,"constrained_decoding":true,"independent_verifier":true}});
    let s = json!({"warmup_ready":true,"enabled":true,"effective_slots":1,"registered_adapters":["evonwork"],"max_ssd_bytes":12288u64<<20,
        "cartridge_ids":[BASE,SESSION,"3","4","5","6","7","8","9","10","11"],"configured_cartridges":11,
        "cartridge_fixture_sha256":{(BASE):state::hex(&Sha256::digest(include_bytes!("../../../../src/evoninfer/data/work-standard.json")))},
        "pinned_cartridges":10,"nvme_entries":10});
    (health, s, Package::load().unwrap().manifest)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_signature_and_manifest() {
        let p = Package::load().unwrap();
        let mut doc: Value = serde_json::from_slice(CATALOG).unwrap();
        doc["catalog"]["weights"][0]["files"][0]["bytes"] = json!(1);
        assert!(signature(&doc).is_err());
        assert_eq!(p.files[0].1 + p.files[1].1, 21651525920);
        let mut m = p.manifest.clone();
        p.verify(&m).unwrap();
        m["shards"][1]["sha256"] = json!("changed");
        assert!(p.verify(&m).is_err());
    }
    #[test]
    fn reject_incomplete_or_wrong_warmup() {
        let (h, s, _) = fixtures();
        health(&h).unwrap();
        presets(&s, 12288).unwrap();
        for (k, v) in [
            ("warmup_ready", json!(false)),
            ("effective_slots", json!(4)),
            ("pinned_cartridges", json!(9)),
            ("nvme_entries", json!(9)),
            ("cartridge_fixture_sha256", json!({})),
            ("max_ssd_bytes", json!(1)),
        ] {
            let mut broken = s.clone();
            broken[k] = v;
            assert!(presets(&broken, 12288).is_err());
        }
        let mut wrong = s.clone();
        wrong["cartridge_ids"][10] = json!(BASE);
        assert!(presets(&wrong, 12288).is_err());
        for key in [
            "backend",
            "version",
            "auth_enabled",
            "request_provenance",
            "native_tool_calling",
            "weights_manifest",
            "structured_output",
        ] {
            let mut wrong = h.clone();
            wrong[key] = Value::Null;
            assert!(health(&wrong).is_err());
        }
    }
}

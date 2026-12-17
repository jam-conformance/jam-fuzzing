//! The report, with the structure and the encoding of the `FuzzerReport` of polkajam-fuzz.
//!
//! `report.bin` is the encoded report. `report.json` has the field names and the value format of
//! jam-types-py: hashes and byte sequences are hex strings with a `0x` prefix, an enum value is
//! its name.

use crate::{
    block::JamSpec,
    codec::{hex, DecodeError, Writer},
    protocol::{PeerInfo, APP_NAME},
    stats::Statistics,
    trace::{keyvals, Hash},
};
use serde::{Serialize, Serializer};
use std::collections::{BTreeMap, BTreeSet};

/// An enum value: its discriminant in the encoding, and its name in the JSON.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Named {
    pub index: u8,
    pub name: &'static str,
}

impl Serialize for Named {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.name)
    }
}

fn as_hex<S: Serializer, T: AsRef<[u8]>>(value: &T, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&hex(value.as_ref()))
}

/// The `profile` and the `fuzzy_profile` of polkajam-fuzz by default.
const PROFILE_FULL: Named = Named {
    index: 255,
    name: "full",
};
/// The `max_work_items` of polkajam-fuzz by default.
const DEFAULT_MAX_WORK_ITEMS: u32 = 5;
const SOURCE_TRACE: Named = Named {
    index: 1,
    name: "trace",
};

#[derive(Clone, Debug, Serialize)]
pub struct ReportConfig {
    pub seed: String,
    pub jam_spec: Named,
    pub max_steps: u32,
    pub safrole: bool,
    pub disputes: bool,
    pub profile: Named,
    pub fuzzy_profile: Named,
    pub max_work_items: u32,
    pub mutation_ratio: f64,
    pub max_mutations: u32,
    pub source: Named,
    pub skip_slots: bool,
    pub version: String,
}

impl ReportConfig {
    /// The configuration of a trace replay. The fields about block generation have the values of
    /// polkajam-fuzz by default. There is no seed and there are no mutations.
    pub fn new(spec: JamSpec, max_steps: u32) -> Self {
        Self {
            seed: String::new(),
            jam_spec: Named {
                index: spec.index(),
                name: spec.name(),
            },
            max_steps,
            safrole: false,
            disputes: false,
            profile: PROFILE_FULL,
            fuzzy_profile: PROFILE_FULL,
            max_work_items: DEFAULT_MAX_WORK_ITEMS,
            mutation_ratio: 0.0,
            max_mutations: 0,
            source: SOURCE_TRACE,
            skip_slots: false,
            version: format!("{APP_NAME} {}", env!("CARGO_PKG_VERSION")),
        }
    }

    fn encode(&self, w: &mut Writer) {
        w.string(&self.seed);
        w.u8(self.jam_spec.index);
        w.u32(self.max_steps);
        w.bool(self.safrole);
        w.bool(self.disputes);
        w.u8(self.profile.index);
        w.u8(self.fuzzy_profile.index);
        w.u32(self.max_work_items);
        w.f64(self.mutation_ratio);
        w.u32(self.max_mutations);
        w.u8(self.source.index);
        w.bool(self.skip_slots);
        w.string(&self.version);
    }
}

/// The target info and statistics. Also the content of a benchmark file.
#[derive(Clone, Debug, Serialize)]
pub struct TargetInfo {
    pub info: PeerInfo,
    pub stats: Statistics,
}

impl TargetInfo {
    /// The JSON of a benchmark file: two-space indent and a final newline.
    pub fn to_json(&self) -> String {
        let mut json = serde_json::to_string_pretty(self).expect("serialization cannot fail");
        json.push('\n');
        json
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RootDiff {
    #[serde(serialize_with = "as_hex")]
    pub exp: Hash,
    #[serde(serialize_with = "as_hex")]
    pub got: Hash,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ValueDiff {
    #[serde(serialize_with = "as_hex")]
    pub exp: Vec<u8>,
    #[serde(serialize_with = "as_hex")]
    pub got: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KeyValueDiff {
    #[serde(serialize_with = "as_hex")]
    pub key: [u8; 31],
    pub diff: ValueDiff,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StateDiff {
    pub roots: RootDiff,
    pub keyvals: Vec<KeyValueDiff>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportDiff {
    pub exp: String,
    pub got: String,
}

/// The failure of a run. `exp` is the value of the trace, `got` is the value of the target.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportError {
    StateDiff(StateDiff),
    ImportResultDiff(ImportDiff),
    Communication(String),
    LocalFatal(String),
}

impl ReportError {
    /// A state difference with only the roots, when the target state is not available.
    pub fn root_diff(exp: Hash, got: Hash) -> Self {
        ReportError::StateDiff(StateDiff {
            roots: RootDiff { exp, got },
            keyvals: Vec::new(),
        })
    }

    /// The state difference: each key with a different value, in key order. A missing value is
    /// empty. `exp_keyvals` and `got_keyvals` are encoded key-values with their length prefix.
    pub fn state_diff(
        exp: Hash,
        exp_keyvals: &[u8],
        got: Hash,
        got_keyvals: &[u8],
    ) -> Result<Self, DecodeError> {
        let exp_map: BTreeMap<_, _> = keyvals(exp_keyvals)?.into_iter().collect();
        let got_map: BTreeMap<_, _> = keyvals(got_keyvals)?.into_iter().collect();
        let keys: BTreeSet<_> = exp_map.keys().chain(got_map.keys()).copied().collect();
        let mut diffs = Vec::new();
        for key in keys {
            let exp_value = exp_map.get(&key).copied();
            let got_value = got_map.get(&key).copied();
            if exp_value == got_value {
                continue;
            }
            diffs.push(KeyValueDiff {
                key,
                diff: ValueDiff {
                    exp: exp_value.unwrap_or_default().to_vec(),
                    got: got_value.unwrap_or_default().to_vec(),
                },
            });
        }
        Ok(ReportError::StateDiff(StateDiff {
            roots: RootDiff { exp, got },
            keyvals: diffs,
        }))
    }

    /// The name of the error kind, as in the JSON.
    pub fn kind(&self) -> &'static str {
        match self {
            ReportError::StateDiff(_) => "state_diff",
            ReportError::ImportResultDiff(_) => "import_result_diff",
            ReportError::Communication(_) => "communication",
            ReportError::LocalFatal(_) => "local_fatal",
        }
    }

    fn encode(&self, w: &mut Writer) {
        match self {
            ReportError::StateDiff(diff) => {
                w.u8(0);
                w.raw(&diff.roots.exp);
                w.raw(&diff.roots.got);
                w.natural(diff.keyvals.len() as u64);
                for kv in &diff.keyvals {
                    w.raw(&kv.key);
                    w.bytes(&kv.diff.exp);
                    w.bytes(&kv.diff.got);
                }
            }
            ReportError::ImportResultDiff(diff) => {
                w.u8(1);
                w.string(&diff.exp);
                w.string(&diff.got);
            }
            ReportError::Communication(text) => {
                w.u8(2);
                w.string(text);
            }
            ReportError::LocalFatal(text) => {
                w.u8(3);
                w.string(text);
            }
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub config: ReportConfig,
    /// The statistics of the trace side: the steps, and the imports that the trace expects. The
    /// tool imports no block itself, so the import times are 0.
    pub stats: Statistics,
    pub target: Option<TargetInfo>,
    pub error: Option<ReportError>,
    /// Always empty: a trace replay has no mutants.
    #[serde(serialize_with = "as_hex_option")]
    pub mutant_of: Option<Hash>,
    pub mutations: Vec<String>,
}

fn as_hex_option<S: Serializer>(value: &Option<Hash>, s: S) -> Result<S::Ok, S::Error> {
    match value {
        Some(hash) => s.serialize_str(&hex(hash)),
        None => s.serialize_none(),
    }
}

impl Report {
    pub fn new(
        config: ReportConfig,
        stats: Statistics,
        target: Option<TargetInfo>,
        error: Option<ReportError>,
    ) -> Self {
        Self {
            config,
            stats,
            target,
            error,
            mutant_of: None,
            mutations: Vec::new(),
        }
    }

    /// The encoded report, the content of `report.bin`.
    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::new();
        self.config.encode(&mut w);
        self.stats.encode(&mut w);
        match &self.target {
            Some(target) => {
                w.u8(1);
                target.info.encode(&mut w);
                target.stats.encode(&mut w);
            }
            None => w.u8(0),
        }
        match &self.error {
            Some(error) => {
                w.u8(1);
                error.encode(&mut w);
            }
            None => w.u8(0),
        }
        match &self.mutant_of {
            Some(hash) => {
                w.u8(1);
                w.raw(hash);
            }
            None => w.u8(0),
        }
        w.natural(self.mutations.len() as u64);
        for mutation in &self.mutations {
            w.string(mutation);
        }
        w.into_inner()
    }

    /// The JSON of the report, the content of `report.json`, with the four-space indent of the
    /// scripts of this repository.
    pub fn to_json(&self) -> String {
        let mut out = Vec::new();
        let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
        let mut serializer = serde_json::Serializer::with_formatter(&mut out, formatter);
        self.serialize(&mut serializer)
            .expect("serialization cannot fail");
        String::from_utf8(out).expect("JSON is UTF-8")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encoded_keyvals(items: &[([u8; 31], &[u8])]) -> Vec<u8> {
        let mut w = Writer::new();
        w.natural(items.len() as u64);
        for (key, value) in items {
            w.raw(key);
            w.bytes(value);
        }
        w.into_inner()
    }

    #[test]
    fn state_diff_in_key_order() {
        let (a, b, c) = ([1u8; 31], [2u8; 31], [3u8; 31]);
        let exp = encoded_keyvals(&[(c, b"x"), (a, b"same"), (b, b"old")]);
        let got = encoded_keyvals(&[(a, b"same"), (b, b"new")]);
        let ReportError::StateDiff(diff) =
            ReportError::state_diff([1; 32], &exp, [2; 32], &got).unwrap()
        else {
            panic!("not a state diff");
        };
        assert_eq!(diff.keyvals.len(), 2);
        assert_eq!(diff.keyvals[0].key, b);
        assert_eq!(
            diff.keyvals[0].diff,
            ValueDiff {
                exp: b"old".to_vec(),
                got: b"new".to_vec()
            }
        );
        assert_eq!(diff.keyvals[1].key, c);
        assert_eq!(
            diff.keyvals[1].diff,
            ValueDiff {
                exp: b"x".to_vec(),
                got: Vec::new()
            }
        );
    }

    #[test]
    fn json_names() {
        let report = Report::new(
            ReportConfig::new(JamSpec::Tiny, 3),
            Statistics::default(),
            None,
            Some(ReportError::Communication("Timeout".into())),
        );
        let json: serde_json::Value = serde_json::from_str(&report.to_json()).unwrap();
        assert_eq!(json["config"]["jam_spec"], "tiny");
        assert_eq!(json["config"]["profile"], "full");
        assert_eq!(json["config"]["source"], "trace");
        assert_eq!(json["error"]["communication"], "Timeout");
        assert_eq!(json["mutant_of"], serde_json::Value::Null);
        assert_eq!(json["target"], serde_json::Value::Null);
    }
}

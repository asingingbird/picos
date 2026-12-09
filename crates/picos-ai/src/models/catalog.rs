//! What the model mirror holds (DESIGN.md §6.8): every artifact picos can
//! download, with the exact size and SHA-256 of each file and its URL on
//! both ModelScope sites, each pinned to a commit so the bytes behind it
//! never change.
//!
//! The mirror is the only source. A model's original publisher can rename,
//! replace, or remove a file, so picos never falls back to it: an artifact
//! that is not on the mirror cannot be downloaded at all.

use std::fmt;

use serde::Serialize;

use super::ModelError;

/// ONNX Runtime, the library OCR and AI upscale run on.
pub const ONNX_RUNTIME: &str = "runtime/onnxruntime";
/// PP-OCRv6 small detection and recognition with its dictionary, plus the
/// PP-OCRv5 Korean recognizer and its dictionary (DESIGN.md §6.9).
pub const PP_OCRV6_SMALL: &str = "ocr/pp-ocrv6-small";
/// PicoDet layout detection, which groups OCR lines into blocks.
pub const PICODET_LAYOUT: &str = "ocr/picodet-layout";
/// Real-ESRGAN's `realesr-general-x4v3` in ONNX, AI upscale's fast model
/// (DESIGN.md §6.8).
pub const REALESR_GENERAL_X4V3: &str = "upscale/realesr-general-x4v3";
/// Real-ESRGAN's `RealESRGAN_x4plus` in ONNX, AI upscale's quality model.
pub const REALESRGAN_X4PLUS: &str = "upscale/realesrgan-x4plus";

/// A feature that needs downloaded artifacts before it can run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Feature {
    /// Text recognition (DESIGN.md §6.9).
    Ocr,
    /// AI upscale (DESIGN.md §6.8), with either of its models.
    Upscale,
}

impl Feature {
    /// The ids of the artifacts the feature uses, all of them.
    pub fn artifacts(self) -> &'static [&'static str] {
        match self {
            Feature::Ocr => &[ONNX_RUNTIME, PP_OCRV6_SMALL, PICODET_LAYOUT],
            Feature::Upscale => &[ONNX_RUNTIME, REALESR_GENERAL_X4V3, REALESRGAN_X4PLUS],
        }
    }
}

/// One of the two ModelScope sites that carry the mirror. Their copies are
/// byte-identical, so a download may start on one and finish on the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Site {
    /// `modelscope.cn`, for mainland China.
    ModelScopeCn,
    /// `www.modelscope.ai`, international.
    ModelScopeAi,
}

impl Site {
    /// The site's host name.
    pub fn host(self) -> &'static str {
        match self {
            Site::ModelScopeCn => "modelscope.cn",
            Site::ModelScopeAi => "www.modelscope.ai",
        }
    }
}

impl fmt::Display for Site {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.host())
    }
}

/// Where one file can be downloaded from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub site: Site,
    pub url: String,
}

/// One file of an artifact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtifactFile {
    /// The file's name once installed: the last part of its mirror path.
    pub name: String,
    /// Its path in the mirror repository, such as
    /// `models/ocr/pp-ocrv6-small/v1/ppocrv6_det.onnx`.
    pub mirror_path: String,
    /// The exact size in bytes.
    pub size: u64,
    /// The SHA-256 of its bytes, in lowercase hex.
    pub sha256: String,
    /// The file on each site, in the order to try them when measuring the
    /// sites cannot tell them apart.
    pub sources: Vec<Source>,
}

/// Whether an artifact can be downloaded here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Availability {
    /// On the mirror: every file with its size, digest, and URLs.
    Published(Vec<ArtifactFile>),
    /// Planned, but not on the mirror yet.
    NotPublished,
    /// Not built for this OS and processor, as ONNX Runtime is not for
    /// Intel Macs (DESIGN.md §6.8).
    Unsupported,
}

/// Something picos can download: a set of files installed together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Artifact {
    /// A stable id, such as `ocr/pp-ocrv6-small`.
    pub id: String,
    /// The version, such as `v1`. A version's files never change; new
    /// bytes get a new version.
    pub version: String,
    /// The upstream license, as an SPDX expression.
    pub license: String,
    pub availability: Availability,
}

impl Artifact {
    /// The files, or why the artifact cannot be downloaded here.
    pub fn files(&self) -> Result<&[ArtifactFile], ModelError> {
        match &self.availability {
            Availability::Published(files) => Ok(files),
            Availability::NotPublished => Err(ModelError::NotPublished {
                id: self.id.clone(),
            }),
            Availability::Unsupported => Err(ModelError::Unsupported {
                id: self.id.clone(),
            }),
        }
    }

    /// The total size of the files in bytes.
    pub fn size(&self) -> Result<u64, ModelError> {
        Ok(self.files()?.iter().map(|file| file.size).sum())
    }
}

/// Every artifact picos knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    artifacts: Vec<Artifact>,
}

impl Catalog {
    /// A catalog of the given artifacts. Picos itself uses
    /// [`Catalog::builtin`]; tests use this to point at local servers.
    pub fn new(artifacts: Vec<Artifact>) -> Self {
        Self { artifacts }
    }

    /// The artifacts on picos's mirror, with ONNX Runtime as built for the
    /// OS, processor, and (on macOS) OS version picos runs on.
    pub fn builtin() -> Self {
        let mut artifacts: Vec<Artifact> = PUBLISHED
            .iter()
            .map(|artifact| Artifact {
                id: artifact.id.to_owned(),
                version: artifact.version.to_owned(),
                license: artifact.license.to_owned(),
                availability: Availability::Published(
                    artifact
                        .files
                        .iter()
                        .map(|file| {
                            let path = format!(
                                "models/{}/{}/{}",
                                artifact.id, artifact.version, file.name
                            );
                            mirror_file(file.name, path, file.size, file.sha256, &artifact.pin)
                        })
                        .collect(),
                ),
            })
            .collect();
        artifacts.push(onnx_runtime(
            std::env::consts::OS,
            std::env::consts::ARCH,
            macos_major(),
        ));
        Self { artifacts }
    }

    /// Every artifact, in catalog order.
    pub fn artifacts(&self) -> &[Artifact] {
        &self.artifacts
    }

    /// The artifact with this id.
    pub fn get(&self, id: &str) -> Result<&Artifact, ModelError> {
        self.artifacts
            .iter()
            .find(|artifact| artifact.id == id)
            .ok_or_else(|| ModelError::Unknown { id: id.to_owned() })
    }

    /// Whether every artifact `feature` needs can be downloaded here. OCR
    /// and AI upscale are hidden where it cannot (DESIGN.md §6.8).
    pub fn offers(&self, feature: Feature) -> bool {
        feature
            .artifacts()
            .iter()
            .all(|id| self.get(id).and_then(Artifact::files).is_ok())
    }
}

/// The mirror's repository, the same on both sites.
const REPO: &str = "bcsoft/buddy-models";

/// A commit of the mirror on each site. Each site has its own history, so
/// the same files sit at different commits.
struct Pin {
    cn: &'static str,
    ai: &'static str,
}

/// The commits that hold the OCR and layout models.
const PIN_OCR: Pin = Pin {
    cn: "308d9932b2eec9453d435735b556e6aaec974605",
    ai: "00c8eb85b01a4eef41758386b3a0cf3874bfbf19",
};

/// The commits that hold ONNX Runtime 1.31.0, uploaded 2026-12-08.
const PIN_RUNTIME: Pin = Pin {
    cn: "4824892162a759b4797b34979e5f73b4dbf731dc",
    ai: "33bd00ace22beb9666c41119ade5881febc67d26",
};

/// The commits that hold the Real-ESRGAN models, uploaded 2026-12-09.
const PIN_UPSCALE: Pin = Pin {
    cn: "fd6ba3d816594799e49c43e61407ea4e0efedcd2",
    ai: "e55bbf98ef23a0736359bbed7076c029b5da8c65",
};

struct StaticFile {
    name: &'static str,
    size: u64,
    sha256: &'static str,
}

/// An artifact whose files sit at `models/<id>/<version>/<name>`.
struct StaticArtifact {
    id: &'static str,
    version: &'static str,
    license: &'static str,
    pin: Pin,
    files: &'static [StaticFile],
}

const PUBLISHED: [StaticArtifact; 4] = [
    StaticArtifact {
        id: PP_OCRV6_SMALL,
        version: "v1",
        license: "Apache-2.0",
        pin: PIN_OCR,
        files: &[
            StaticFile {
                name: "ppocrv6_det.onnx",
                size: 9_880_512,
                sha256: "d73e0058b7a8086bbd57f3d10b8bcd4ff95363f67e06e2762b5e814fe9c9410e",
            },
            StaticFile {
                name: "ppocrv6_rec.onnx",
                size: 21_159_378,
                sha256: "5435fd747c9e0efe15a96d0b378d5bd157e9492ed8fd80edf08f30d02fa24634",
            },
            StaticFile {
                name: "ppocrv6_dict.txt",
                size: 74_947,
                sha256: "b5f2bfe2bdd9448429e3e82b51c789775d9b42f2403d082b00662eb77e401c5d",
            },
            StaticFile {
                name: "korean_rec.onnx",
                size: 13_418_787,
                sha256: "92f0b7785e64fc9090106a241cf4c1eb97472824558272751b88a2a4476d3a08",
            },
            StaticFile {
                name: "korean_dict.txt",
                size: 47_451,
                sha256: "a88071c68c01707489baa79ebe0405b7beb5cca229f4fc94cc3ef992328802d7",
            },
        ],
    },
    StaticArtifact {
        id: PICODET_LAYOUT,
        version: "v1",
        license: "Apache-2.0",
        pin: PIN_OCR,
        files: &[StaticFile {
            name: "layout_cdla.onnx",
            size: 7_423_528,
            sha256: "25b1f27ec56aa932a48f30cbd6293c358a156280f4b20b0a973bab210c39f62c",
        }],
    },
    StaticArtifact {
        id: REALESR_GENERAL_X4V3,
        version: "v1",
        license: "BSD-3-Clause",
        pin: PIN_UPSCALE,
        files: &[
            StaticFile {
                name: "realesr-general-x4v3.onnx",
                size: 4_866_418,
                sha256: "5518a106453e751655edc12f208973207ab8355d0cafc1816b8a9041b01810dd",
            },
            REAL_ESRGAN_LICENSE,
            REAL_ESRGAN_NOTICE,
        ],
    },
    StaticArtifact {
        id: REALESRGAN_X4PLUS,
        version: "v1",
        license: "BSD-3-Clause",
        pin: PIN_UPSCALE,
        files: &[
            StaticFile {
                name: "RealESRGAN_x4plus.onnx",
                size: 67_051_640,
                sha256: "bf63beab74f7be18123d07f47e686367ff44d4b937fb0555d561fce10f1c468d",
            },
            REAL_ESRGAN_LICENSE,
            REAL_ESRGAN_NOTICE,
        ],
    },
];

/// Real-ESRGAN's BSD-3-Clause license and the notice of the conversion,
/// installed beside each model as the runtime installs Microsoft's.
const REAL_ESRGAN_LICENSE: StaticFile = StaticFile {
    name: "LICENSE",
    size: 1_519,
    sha256: "4a699ec4863d96a91fc265948a0c90033f7e8735d515524dcf3444736406e0c2",
};
const REAL_ESRGAN_NOTICE: StaticFile = StaticFile {
    name: "NOTICE",
    size: 1_766,
    sha256: "e5aee0689ac49550f06f2b5aeca5c278437ad4a5ea2adb2128a71d5f1953de3d",
};

/// ONNX Runtime 1.31.0 as Microsoft builds it, one library per platform,
/// named as Microsoft ships it (DESIGN.md §6.8). Each sits at
/// `models/runtime/onnxruntime/v1/<platform>/<name>` on the mirror, and
/// installs with Microsoft's license and third-party notices from
/// `models/runtime/onnxruntime/v1/`.
const ONNX_RUNTIME_VERSION: &str = "v1";
const ONNX_RUNTIME_BUILDS: [RuntimeBuild; 3] = [
    RuntimeBuild {
        os: "windows",
        arch: "x86_64",
        platform: "windows-x86_64",
        name: "onnxruntime.dll",
        minimum_macos: None,
        published: Some(Published {
            size: 17_253_176,
            sha256: "0c42dc4e278f0968fdf9ebf1b1e54a74c657a9942e70803e453c91993451cf4c",
            pin: PIN_RUNTIME,
        }),
    },
    RuntimeBuild {
        os: "linux",
        arch: "x86_64",
        platform: "linux-x86_64",
        name: "libonnxruntime.so.1.31.0",
        minimum_macos: None,
        published: Some(Published {
            size: 29_345_384,
            sha256: "469849977cb60744ea160927e1a3a0643fd4c55c0aff743251c6d293402e334e",
            pin: PIN_RUNTIME,
        }),
    },
    RuntimeBuild {
        os: "macos",
        arch: "aarch64",
        platform: "macos-aarch64",
        name: "libonnxruntime.1.31.0.dylib",
        // The `LC_BUILD_VERSION` of Microsoft's build.
        minimum_macos: Some(14),
        published: Some(Published {
            size: 44_830_288,
            sha256: "2a50a63e7f41f8d4d551d3ee47248df3864f6540109fce8ad520ca3b51af4b70",
            pin: PIN_RUNTIME,
        }),
    },
];

/// Microsoft's license and notices, the same for every build.
const ONNX_RUNTIME_NOTICES: [StaticFile; 2] = [
    StaticFile {
        name: "LICENSE",
        size: 1_073,
        sha256: "2f07c72751aed99790b8a4869cf2311df85a860b22ded05fa22803587a48922c",
    },
    StaticFile {
        name: "ThirdPartyNotices.txt",
        size: 338_088,
        sha256: "143764b952fdb1a7c69ce653bfba74a7744d6a8a573bfb73e235fba356c83de3",
    },
];

/// The ONNX Runtime library for one platform.
struct RuntimeBuild {
    /// [`std::env::consts::OS`] and [`std::env::consts::ARCH`] of the
    /// platform it runs on.
    os: &'static str,
    arch: &'static str,
    /// Its folder on the mirror.
    platform: &'static str,
    name: &'static str,
    /// The oldest major macOS version the library loads on.
    minimum_macos: Option<u32>,
    /// `None` until it is on the mirror; publishing it is replacing this
    /// with its size, SHA-256, and the commits that hold it.
    published: Option<Published>,
}

struct Published {
    size: u64,
    sha256: &'static str,
    pin: Pin,
}

/// The ONNX Runtime artifact for the given platform; `macos` is the major
/// macOS version, when it runs on macOS.
fn onnx_runtime(os: &str, arch: &str, macos: Option<u32>) -> Artifact {
    let build = ONNX_RUNTIME_BUILDS
        .iter()
        .find(|build| build.os == os && build.arch == arch)
        .filter(|build| build.minimum_macos.is_none_or(|least| macos >= Some(least)));
    let availability = match build {
        None => Availability::Unsupported,
        Some(RuntimeBuild {
            published: None, ..
        }) => Availability::NotPublished,
        Some(RuntimeBuild {
            platform,
            name,
            published: Some(published),
            ..
        }) => {
            let folder = format!("models/{ONNX_RUNTIME}/{ONNX_RUNTIME_VERSION}");
            let library = mirror_file(
                name,
                format!("{folder}/{platform}/{name}"),
                published.size,
                published.sha256,
                &published.pin,
            );
            let notices = ONNX_RUNTIME_NOTICES.iter().map(|file| {
                let path = format!("{folder}/{}", file.name);
                mirror_file(file.name, path, file.size, file.sha256, &published.pin)
            });
            Availability::Published(std::iter::once(library).chain(notices).collect())
        }
    };
    Artifact {
        id: ONNX_RUNTIME.to_owned(),
        version: ONNX_RUNTIME_VERSION.to_owned(),
        license: "MIT".to_owned(),
        availability,
    }
}

/// The major version of the macOS picos runs on; `None` elsewhere.
#[cfg(target_os = "macos")]
fn macos_major() -> Option<u32> {
    let version = objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersion();
    u32::try_from(version.majorVersion).ok()
}

#[cfg(not(target_os = "macos"))]
fn macos_major() -> Option<u32> {
    None
}

fn mirror_file(
    name: &str,
    mirror_path: String,
    size: u64,
    sha256: &str,
    pin: &Pin,
) -> ArtifactFile {
    let url = |site: Site, commit: &str| Source {
        site,
        url: format!(
            "https://{}/models/{REPO}/resolve/{commit}/{mirror_path}",
            site.host()
        ),
    };
    ArtifactFile {
        name: name.to_owned(),
        sources: vec![
            url(Site::ModelScopeCn, pin.cn),
            url(Site::ModelScopeAi, pin.ai),
        ],
        mirror_path,
        size,
        sha256: sha256.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Catches a mistake made when filling in an entry: a digest or URL
    /// typed wrong would only show up as a failed download on a user's
    /// machine.
    #[test]
    fn every_published_file_is_complete() {
        let mut catalogs = vec![Catalog::builtin()];
        // Every runtime build, as if each were published, so the shape of
        // its URLs is checked before any of them is.
        for build in &ONNX_RUNTIME_BUILDS {
            if build.published.is_some() {
                let artifact = onnx_runtime(build.os, build.arch, build.minimum_macos);
                catalogs.push(Catalog::new(vec![artifact]));
            }
        }
        for catalog in &catalogs {
            for artifact in catalog.artifacts() {
                let Ok(files) = artifact.files() else {
                    continue;
                };
                assert!(!files.is_empty(), "{}", artifact.id);
                for (i, file) in files.iter().enumerate() {
                    assert!(file.size > 0, "{}", file.mirror_path);
                    assert!(
                        file.sha256.len() == 64
                            && file
                                .sha256
                                .bytes()
                                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
                        "{}",
                        file.mirror_path
                    );
                    let prefix = format!("models/{}/{}/", artifact.id, artifact.version);
                    assert!(
                        file.mirror_path.starts_with(&prefix),
                        "{}",
                        file.mirror_path
                    );
                    assert!(file.mirror_path.ends_with(&format!("/{}", file.name)));
                    assert!(files[..i].iter().all(|other| other.name != file.name));
                    let sites: Vec<Site> = file.sources.iter().map(|s| s.site).collect();
                    assert_eq!(sites, [Site::ModelScopeCn, Site::ModelScopeAi]);
                    for source in &file.sources {
                        assert!(
                            source
                                .url
                                .starts_with(&format!("https://{}/", source.site.host()))
                        );
                        assert!(source.url.ends_with(&format!("/{}", file.mirror_path)));
                    }
                }
            }
        }
    }

    #[test]
    fn ocr_needs_the_runtime_ocr_and_layout() {
        let catalog = Catalog::builtin();
        for id in Feature::Ocr.artifacts() {
            assert!(catalog.get(id).is_ok(), "{id}");
        }
    }

    #[test]
    fn runtime_is_unsupported_on_intel_and_older_macs() {
        let intel_mac = onnx_runtime("macos", "x86_64", Some(15));
        assert!(matches!(
            intel_mac.files(),
            Err(ModelError::Unsupported { .. })
        ));
        let sonoma = onnx_runtime("macos", "aarch64", Some(14));
        assert!(!matches!(sonoma.availability, Availability::Unsupported));
        let ventura = onnx_runtime("macos", "aarch64", Some(13));
        assert!(matches!(
            ventura.files(),
            Err(ModelError::Unsupported { .. })
        ));
    }

    #[test]
    fn runtime_installs_with_its_license() {
        for build in &ONNX_RUNTIME_BUILDS {
            let artifact = onnx_runtime(build.os, build.arch, build.minimum_macos);
            match build.published {
                None => assert!(matches!(
                    artifact.files(),
                    Err(ModelError::NotPublished { .. })
                )),
                Some(_) => {
                    let names: Vec<&str> = artifact
                        .files()
                        .unwrap()
                        .iter()
                        .map(|f| f.name.as_str())
                        .collect();
                    assert_eq!(names, [build.name, "LICENSE", "ThirdPartyNotices.txt"]);
                }
            }
        }
    }
}

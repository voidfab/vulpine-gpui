//! The VRM import (feature `vrm`, moved out of the kit's VRM scene): a VRM 1.0 file, else a 0.x one, read by
//! omuzaki's importers and prepared as a humanoid avatar (its meshes, MToon materials, expressions, spring chains), on
//! the CPU. What draws it (omuzaki's renderer on a view's device, the rig's springs and constraints, the expression
//! routes) stays with the scene that consumes it.

use omuzaki_avatar_api::avatar::ImportedAvatar;
use omuzaki_avatar_api::def::{AvatarDef, AvatarSource, SourceFormat};
use omuzaki_io_api::{
    run_import, AvatarPermission, CommercialUsage, CreditNotation, ImportCtx, ImportInput,
    ImportOptions, Modification, VrmMeta,
};
use omuzaki_io_ops::prepare::avatar::to_avatar;
use omuzaki_io_vrm::{Vrm0Importer, Vrm1Importer};
use omuzaki_render_api::MtoonSupport;
use omuzaki_store_api::{ContentHash, Provenance};

/// A VRM imported and prepared.
pub struct Imported {
    pub avatar: ImportedAvatar,
    /// `1.0` or `0.x`.
    pub version: &'static str,
    /// The preparation's findings (what it fixed, dropped or could not map).
    pub findings: usize,
    /// The import's and the preparation's findings in words (`severity: rule: message (location)`), for local intake
    /// inspection.
    pub finding_details: Vec<String>,
    /// Who made the model and what its license lets a user do with it, in words.
    pub meta: Meta,
}

/// What a VRM says about itself (`VRMC_vrm.meta`, or a 0.x meta read in its terms), in words a window shows beside the
/// model: the VRM spec asks an app to show the license of the avatar it draws.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Meta {
    /// The model's name (`meta.name`, 0.x `title`).
    pub title: String,
    pub version: Option<String>,
    /// Authors, creator first.
    pub authors: Vec<String>,
    /// The license as an SPDX id or a `LicenseRef-` id (`CC0-1.0`, `LicenseRef-VRM-Public-License-1.0`,
    /// `LicenseRef-Unknown`), as the import recorded it.
    pub license: String,
    /// The license document the terms refer to.
    pub license_url: String,
    /// A further license or permission document, when the file names one.
    pub other_license_url: Option<String>,
    /// Who may perform as the avatar: `only the author`, `separately licensed people` or `everyone`.
    pub avatar_use: &'static str,
    /// Commercial use: `personal, non-profit`, `personal, profit` or `corporations too`.
    pub commercial: &'static str,
    /// Whether the model may be redistributed.
    pub redistribution: bool,
    /// What may be done to it: `no modification`, `modification` or `modification and redistribution`.
    pub modification: &'static str,
    /// The credit line to show with the model, when its license requires one.
    pub credit: Option<String>,
}

impl Meta {
    /// The words of `meta` and the import's license record `provenance` (`None`: the license reads as unknown).
    pub fn from_parts(meta: &VrmMeta, provenance: Option<&Provenance>) -> Meta {
        let terms = &meta.terms;
        Meta {
            title: meta.name.clone(),
            version: meta.version.clone(),
            authors: meta.authors.clone(),
            license: provenance.map_or_else(|| "LicenseRef-Unknown".into(), |p| p.licence.clone()),
            license_url: meta.license_url.clone(),
            other_license_url: meta.other_license_url.clone(),
            avatar_use: match terms.avatar_permission {
                AvatarPermission::OnlyAuthor => "only the author",
                AvatarPermission::OnlySeparatelyLicensedPerson => "separately licensed people",
                AvatarPermission::Everyone => "everyone",
            },
            commercial: match terms.commercial_usage {
                CommercialUsage::PersonalNonProfit => "personal, non-profit",
                CommercialUsage::PersonalProfit => "personal, profit",
                CommercialUsage::Corporation => "corporations too",
            },
            redistribution: terms.allow_redistribution,
            modification: match terms.modification {
                Modification::Prohibited => "no modification",
                Modification::AllowModification => "modification",
                Modification::AllowModificationRedistribution => "modification and redistribution",
            },
            credit: (terms.credit_notation == CreditNotation::Required)
                .then(|| provenance.and_then(|p| p.attribution.clone()))
                .flatten(),
        }
    }

    /// One line for a side panel: `Cool Tiger by A; CC0-1.0; avatar: everyone; commercial: personal, profit;
    /// redistribution allowed; modification and redistribution`.
    pub fn line(&self) -> String {
        let title = if self.title.trim().is_empty() {
            "untitled"
        } else {
            self.title.trim()
        };
        let by = if self.authors.is_empty() {
            String::new()
        } else {
            format!(" by {}", self.authors.join(", "))
        };
        let version = self
            .version
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .map(|v| format!(" {}", v.trim()))
            .unwrap_or_default();
        let redistribution = if self.redistribution {
            "redistribution allowed"
        } else {
            "no redistribution"
        };
        let credit = self
            .credit
            .as_deref()
            .map(|c| format!("; credit: {c}"))
            .unwrap_or_default();
        format!(
            "{title}{version}{by}; {}; avatar: {}; commercial: {}; {redistribution}; {}{credit}",
            self.license, self.avatar_use, self.commercial, self.modification
        )
    }
}

/// Why a VRM could not be imported: the importers' or the preparation's words, naming the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportError(pub String);

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ImportError {}

/// Imports the VRM held in `bytes`, called `file`: VRM 1.0 first, then 0.x. The words of a refusal name the file.
///
/// The caller links omuzaki's renderer first (`omuzaki_render::link()`) when it draws the avatar: the shading
/// programs are the renderer's registrations, and this crate links no renderer.
pub fn import(bytes: &[u8], file: &str) -> Result<Imported, ImportError> {
    // the registrations an omuzaki app makes at startup: importers and contracts
    omuzaki_io_vrm::link();
    omuzaki_io_ops::link();
    omuzaki_avatar::link();
    let options = ImportOptions::default();
    let input = ImportInput::new(bytes).named(file);
    let ctx = ImportCtx::new(&options);
    let (outcome, format, version) = match run_import(&Vrm1Importer, &input, &ctx) {
        Ok(o) => (o, SourceFormat::Vrm1, "1.0"),
        Err(_) => {
            let o = run_import(&Vrm0Importer, &input, &ctx).map_err(|e| {
                ImportError(format!("{file}: VRM 1.0 and 0.x both refused it: {e}"))
            })?;
            (o, SourceFormat::Vrm0, "0.x")
        }
    };
    let def = AvatarDef::new(AvatarSource::new(ContentHash([0x31; 32]), format, file));
    let (avatar, report) = to_avatar(&outcome.scene, &def, MtoonSupport::ALL)
        .map_err(|e| ImportError(format!("{file}: {e}")))?;
    let finding_details = outcome
        .report
        .findings
        .iter()
        .chain(&report.findings)
        .map(|finding| {
            format!(
                "{:?}: {}: {} ({})",
                finding.severity,
                finding.rule,
                finding.message,
                finding.location.as_deref().unwrap_or("model")
            )
        })
        .collect();
    let meta = Meta::from_parts(&outcome.scene.meta, outcome.scene.provenance.as_ref());
    Ok(Imported {
        avatar,
        version,
        findings: report.findings.len(),
        finding_details,
        meta,
    })
}

#[cfg(test)]
#[path = "vrm_tests.rs"]
mod tests;

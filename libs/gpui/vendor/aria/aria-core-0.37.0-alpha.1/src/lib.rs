//! vulpine's subset of A.R.I.A's `aria-core`: the physics3 particle-chain solver ([`physics`]), the motion3 curve
//! player ([`motion`]) and the import ceilings they cite ([`asset_limits`]), each upstream's file unchanged
//! (`../UPSTREAM.sha256`). This file and [`rig`] are vulpine's, not upstream's.
pub mod asset_limits;
pub mod motion;
pub mod physics;
pub mod rig;

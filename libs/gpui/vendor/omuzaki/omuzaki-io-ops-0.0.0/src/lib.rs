//! The op layer for model import and export (spec v3 §6, §27 EX-01/EX-02), trimmed by vulpine
//! to the preparation of an imported model as an avatar and the conversions it calls. The change against upstream's
//! lib.rs is in `omuzaki-vulpine.patch`; the dropped modules (the ops, gather, fit, limits, messages) are listed in
//! the README beside it.
//!
//! | Module | Holds |
//! |---|---|
//! | [`convert::bones`], [`convert::colour`] | the bone and colour tables |
//! | [`convert::material`], [`convert::texture`] | toon and `MToon` materials, PNG textures |
//! | [`prepare::humanoid`] | `auto_map`, `apply`: propose the humanoid bones of a skinned skeleton, with an override table |
//! | [`prepare::tpose`], [`prepare::cleanup`] | an imported rest turned onto the T-pose; welding, merging and dropping unused data |
//! | [`prepare::arkit`], [`prepare::arkit_shapes`] | the `ARKit` channels a model can already express, and the rest made from its geometry |
//! | [`prepare::avatar`] | `to_avatar`: the whole preparation of a model as an `ImportedAvatar` |
#![deny(missing_docs)]

pub mod convert;
pub mod prepare;

omuzaki_core::define_link! {
    omuzaki_avatar_api::link();
    omuzaki_char_api::link();
}

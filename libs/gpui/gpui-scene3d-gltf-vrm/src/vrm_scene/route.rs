//! How each expression reaches the model.
//!
//! omuzaki's evaluator turns channels into expression weights through the avatar's drivers, and its preparation
//! composes ARKit channels from a VRM's presets only partly: angry gives the brows, sad the inner brow, and relaxed,
//! surprised and ih give nothing. So the scene binds every preset an [`Expression`] names, when the model has it, to a
//! `customNN` channel of its own (the channel table's slots for character-specific toggles), and drives the whole
//! preset through it: its morphs, its colour and UV binds, its overrides. A model without the preset falls back to the
//! ARKit channels ([`Expression::channels`]) when every one of them reaches an expression; otherwise the expression
//! reaches nothing and [`Routes::missing`] says so.
//!
//! Binding happens once, on the CPU, before the evaluator's tables are built. A custom channel the file already drives
//! is never taken.

use omuzaki_anim_api::{Channel, ChannelBuf, CUSTOM_COUNT};
use omuzaki_avatar_api::avatar::ImportedAvatar;
use omuzaki_avatar_api::expression::AvatarExpression;
use omuzaki_io_api::ExpressionName;

use crate::avatar::{Expression, EXPRESSIONS};

/// A declared preset is available only when it can change the rendered model.
fn effective(expression: &AvatarExpression) -> bool {
    expression
        .morph
        .iter()
        .any(|bind| bind.weight.is_finite() && bind.weight != 0.0)
        || expression.colour.iter().any(|bind| {
            bind.base.is_finite() && bind.target.is_finite() && bind.base != bind.target
        })
        || expression.uv.iter().any(|bind| {
            bind.base_scale.is_finite()
                && bind.scale.is_finite()
                && bind.base_offset.is_finite()
                && bind.offset.is_finite()
                && (bind.base_scale != bind.scale || bind.base_offset != bind.offset)
        })
}

/// Where one expression's weight goes.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Route {
    /// The model's own preset, through the custom channel bound to it.
    Preset(Channel),
    /// The ARKit channels the preparation composed from the preset (or the model's own perfect-sync shapes).
    Arkit(&'static [Channel]),
    /// Nothing on this model.
    Missing,
}

/// Every expression's route, in [`Expression::ALL`] order.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Routes([Route; EXPRESSIONS]);

impl Default for Routes {
    fn default() -> Routes {
        Routes([Route::Missing; EXPRESSIONS])
    }
}

impl Routes {
    /// Binds the presets `avatar` has to free custom channels and picks each expression's route.
    pub fn bind(avatar: &mut ImportedAvatar) -> Routes {
        let mut free = (0..CUSTOM_COUNT)
            .filter_map(Channel::custom)
            .filter(|c| avatar.drivers.get(*c).is_none())
            .collect::<Vec<_>>()
            .into_iter();
        let mut routes = Routes::default();
        for expression in Expression::ALL {
            let preset = avatar
                .face()
                .expression(&ExpressionName::Preset(expression.preset()))
                .filter(|ix| avatar.expressions.get(ix.index()).is_some_and(effective));
            let arkit = expression.channels();
            let reaches = |c: &Channel| {
                avatar
                    .drivers
                    .get(*c)
                    .and_then(|ix| avatar.expressions.get(ix.index()))
                    .is_some_and(effective)
            };
            let arkit_route = !arkit.is_empty() && arkit.iter().all(reaches);
            // a free channel is taken only for a preset the model has
            let channel = if preset.is_some() { free.next() } else { None };
            routes.0[expression.index()] = match (preset, channel) {
                (Some(ix), Some(channel)) => {
                    avatar.drivers.set(channel, Some(ix));
                    Route::Preset(channel)
                }
                _ if arkit_route => Route::Arkit(arkit),
                _ => Route::Missing,
            };
        }
        routes
    }

    /// The route of `expression`.
    pub fn of(&self, expression: Expression) -> Route {
        self.0[expression.index()]
    }

    /// Sets `expression`'s channels to `weight`.
    pub fn apply(&self, expression: Expression, weight: f32, channels: &mut ChannelBuf) {
        match self.of(expression) {
            Route::Preset(channel) => channels.set(channel, weight),
            Route::Arkit(arkit) => {
                for channel in arkit {
                    channels.set(*channel, weight);
                }
            }
            Route::Missing => {}
        }
    }

    /// The expressions that reach their own preset, by question id.
    pub fn presets(&self) -> Vec<&'static str> {
        self.named(|r| matches!(r, Route::Preset(_)))
    }

    /// The expressions that reach nothing on this model, by question id.
    pub fn missing(&self) -> Vec<&'static str> {
        self.named(|r| matches!(r, Route::Missing))
    }

    fn named(&self, keep: impl Fn(Route) -> bool) -> Vec<&'static str> {
        Expression::ALL
            .into_iter()
            .filter(|e| keep(self.of(*e)))
            .map(Expression::question)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use omuzaki_avatar_api::expression::{AvatarExpression, ColourBind, MorphBind, UvBind};
    use omuzaki_char_api::MaterialName;
    use omuzaki_core::glam::{Vec2, Vec4};
    use omuzaki_io_api::ColorBindKind;

    #[test]
    fn empty_and_zero_weight_presets_are_not_effective() {
        let mut expression =
            AvatarExpression::new(ExpressionName::Preset(Expression::Happy.preset()));
        assert!(!effective(&expression));
        expression.morph.push(MorphBind::new(0, 0, 0.0));
        assert!(!effective(&expression));
        expression.morph[0].weight = f32::NAN;
        assert!(!effective(&expression));
        expression.morph[0].weight = 1.0;
        assert!(effective(&expression));
    }

    #[test]
    fn material_only_presets_require_a_finite_change() {
        let mut expression =
            AvatarExpression::new(ExpressionName::Preset(Expression::Happy.preset()));
        expression.colour.push(ColourBind::new(
            MaterialName::new("face").unwrap(),
            ColorBindKind::Color,
            Vec4::ONE,
            Vec4::ONE,
        ));
        assert!(!effective(&expression));
        expression.colour[0].target = Vec4::ZERO;
        assert!(effective(&expression));
        expression.colour[0].target = Vec4::splat(f32::NAN);
        assert!(!effective(&expression));
        expression.colour.clear();
        expression.uv.push(UvBind::new(
            MaterialName::new("face").unwrap(),
            Vec2::ONE,
            Vec2::ZERO,
        ));
        assert!(!effective(&expression));
        expression.uv[0].offset = Vec2::splat(0.5);
        assert!(effective(&expression));
        expression.uv[0].scale = Vec2::splat(f32::INFINITY);
        assert!(!effective(&expression));
    }
}

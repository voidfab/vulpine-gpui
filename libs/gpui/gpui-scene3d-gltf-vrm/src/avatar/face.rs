//! The expression override table ("Overrides"): which expression outranks which, so an emotion pick never fights the
//! blink, the gaze or the lips.
//!
//! The rule is VRM 1.0's (`VRMC_vrm` expressions: `overrideBlink`, `overrideLookAt`, `overrideMouth`, each `none`,
//! `block` or `blend`; bevy_vrm1's `expressions.rs` reads it the same way): every expression adds a rate to each
//! category it overrides (`block`: 1 once its weight is above 0, `blend`: its weight), and each category is drawn at
//! `1 - min(rate, 1)` of its weight. The categories are the blink, the eyes' look-at and the five lip vowels; the
//! emotions are never overridden.
//!
//! The table is the floor every rig gets, whether it is a VRM, a Live2D model or the puppet2d fox: the emotions blend
//! the blink out (a smile's closed eyes and a blink do not stack past shut), surprise blocks it (wide eyes do not
//! blink), and no emotion touches the lips (a smiling fox still talks) or the look-at. A VRM's own declared overrides
//! still apply inside its preset on top of this.

use super::picks::{Expression, Weights, EXPRESSIONS};

/// How an expression overrides a category.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Override {
    /// Leaves it alone.
    None,
    /// Shuts it while the expression is on at all.
    Block,
    /// Scales it down by the expression's weight.
    Blend,
}

impl Override {
    /// The rate the expression at `weight` adds to the category it overrides.
    pub fn rate(self, weight: f32) -> f32 {
        match self {
            Override::None => 0.0,
            Override::Block => {
                if weight > 0.0 {
                    1.0
                } else {
                    0.0
                }
            }
            Override::Blend => weight.clamp(0.0, 1.0),
        }
    }

    /// The override a VRM file names (`none`, `block`, `blend`); anything else is `none`, as the spec says.
    pub fn parse(word: &str) -> Override {
        match word {
            "block" => Override::Block,
            "blend" => Override::Blend,
            _ => Override::None,
        }
    }
}

/// What one expression overrides.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Overrides {
    pub blink: Override,
    pub look_at: Override,
    pub mouth: Override,
}

const NONE: Overrides = Overrides {
    blink: Override::None,
    look_at: Override::None,
    mouth: Override::None,
};

/// The contract's table: what each expression overrides.
pub const fn overrides(expression: Expression) -> Overrides {
    match expression {
        Expression::Happy | Expression::Angry | Expression::Sad | Expression::Relaxed => {
            Overrides {
                blink: Override::Blend,
                ..NONE
            }
        }
        Expression::Surprised => Overrides {
            blink: Override::Block,
            ..NONE
        },
        Expression::Blink
        | Expression::Aa
        | Expression::Ih
        | Expression::Ou
        | Expression::Ee
        | Expression::Oh => NONE,
    }
}

/// The category an expression's own weight belongs to.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Category {
    Emotion,
    Blink,
    Mouth,
}

/// Where `expression` sits.
pub const fn category(expression: Expression) -> Category {
    match expression {
        Expression::Blink => Category::Blink,
        Expression::Aa | Expression::Ih | Expression::Ou | Expression::Ee | Expression::Oh => {
            Category::Mouth
        }
        Expression::Happy
        | Expression::Angry
        | Expression::Sad
        | Expression::Relaxed
        | Expression::Surprised => Category::Emotion,
    }
}

/// A frame's face after the overrides.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Composed {
    /// Every expression's weight to draw, in [`Expression::ALL`] order.
    pub weights: Weights,
    /// The share of the blink left (1: untouched).
    pub blink: f32,
    /// The share of the eyes' look-at left.
    pub look_at: f32,
    /// The share of the lips left.
    pub mouth: f32,
}

impl Composed {
    /// The weight to draw `expression` at.
    pub fn get(&self, expression: Expression) -> f32 {
        self.weights[expression.index()]
    }
}

/// `drawn` (one weight per expression, before the overrides) composed under the table.
pub fn compose(drawn: &Weights) -> Composed {
    compose_with(drawn, overrides)
}

/// The same under another table (a VRM's own declared overrides, a test's).
pub fn compose_with(drawn: &Weights, table: impl Fn(Expression) -> Overrides) -> Composed {
    let (mut blink, mut look_at, mut mouth) = (0.0f32, 0.0f32, 0.0f32);
    for e in Expression::ALL {
        let w = drawn[e.index()].clamp(0.0, 1.0);
        let o = table(e);
        blink += o.blink.rate(w);
        look_at += o.look_at.rate(w);
        mouth += o.mouth.rate(w);
    }
    let (blink, look_at, mouth) = (
        1.0 - blink.min(1.0),
        1.0 - look_at.min(1.0),
        1.0 - mouth.min(1.0),
    );
    let mut weights = [0.0; EXPRESSIONS];
    for e in Expression::ALL {
        let w = drawn[e.index()].clamp(0.0, 1.0);
        weights[e.index()] = match category(e) {
            Category::Emotion => w,
            Category::Blink => w * blink,
            Category::Mouth => w * mouth,
        };
    }
    Composed {
        weights,
        blink,
        look_at,
        mouth,
    }
}

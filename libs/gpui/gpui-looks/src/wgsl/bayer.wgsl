// The Bayer matrix's rank: the one ordered-dither threshold of the libraries' and the apps' WGSL, put before a shader
// that dithers (`vulpine_gpui_looks::wgsl::BAYER`; the dither, dither sheet, palette and diorama passes include it). It
// binds nothing and declares functions only.

// The closed-form Bayer rank of the side-2^k matrix at (x, y), 0..4^k (crate::dither::bayer, its CPU twin): each
// coordinate bit pair is one digit of the 2x2 base matrix [[0, 2], [3, 1]] (2(x^y) + y), the lowest bits the highest
// digit. Only the low k bits of each coordinate are read, so a pixel needs no wrap. k <= 16 (the rank's 2k bits fit a
// u32).
fn bayer(x: u32, y: u32, k: u32) -> u32 {
    var v = 0u;
    for (var i = 0u; i < k; i++) {
        let xb = (x >> i) & 1u;
        let yb = (y >> i) & 1u;
        v = (v << 2u) | (((xb ^ yb) << 1u) | yb);
    }
    return v;
}

// The rank at a cell as a threshold in [0, 1): rank / 4^k, exact for k <= 12 (an f32 holds 24 bits; a larger k is
// read as 12). A cell's coordinates may be negative (two's complement keeps each bit's parity, as floor halving does).
fn bayer_unit(cell: vec2i, k: u32) -> f32 {
    let c = bitcast<vec2u>(cell);
    let n = min(k, 12u);
    return f32(bayer(c.x, c.y, n)) / f32(1u << (2u * n));
}

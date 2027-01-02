//! Vectors as whole numbers of eight bits: a quarter of the room, and the order of what lies close stays.

/// The greatest number of a kept vector.
const GREATEST: f32 = 127.0;

/// A vector as it is kept: each number as a share of the greatest one. Nothing for one without a direction.
pub(crate) fn kept(vector: &[f32]) -> Option<Vec<u8>> {
    let greatest = vector
        .iter()
        .fold(0.0_f32, |most, number| most.max(number.abs()));
    (greatest > 0.0 && greatest.is_finite()).then(|| {
        vector
            .iter()
            .map(|number| whole(number / greatest * GREATEST))
            .collect()
    })
}

/// The whole number closest to one from -127 to 127, as a byte with a sign. Among the numbers of this size a
/// step of the last bit is one, so that the sum is rounded and its last byte says which number it is.
fn whole(number: f32) -> u8 {
    const STEP_OF_ONE: f32 = 12_582_912.0;
    let [last, ..] = (number + STEP_OF_ONE).to_bits().to_le_bytes();
    last
}

/// The cosine of the angle between two kept vectors. Nothing for vectors of two lengths.
pub(crate) fn cosine(left: &[u8], right: &[u8]) -> Option<f64> {
    if left.len() != right.len() {
        return None;
    }
    let (mut dot, mut of_left, mut of_right) = (0_i32, 0_i32, 0_i32);
    for (a, b) in left.iter().zip(right) {
        let (a, b) = (i32::from(a.cast_signed()), i32::from(b.cast_signed()));
        dot += a * b;
        of_left += a * a;
        of_right += b * b;
    }
    let lengths = (f64::from(of_left) * f64::from(of_right)).sqrt();
    (lengths > 0.0).then(|| f64::from(dot) / lengths)
}

#[cfg(test)]
mod tests {
    use super::{cosine, kept};

    #[test]
    fn a_kept_vector_points_where_the_vector_did() {
        assert_eq!(kept(&[0.5, -0.5, 0.25, 0.0]), Some(vec![127, 129, 64, 0]));
        assert_eq!(kept(&[0.0, 0.0]), None);
        let of = |left: &[f32], right: &[f32]| cosine(&kept(left).unwrap(), &kept(right).unwrap());
        assert!((of(&[0.6, 0.8], &[0.3, 0.4]).unwrap() - 1.0).abs() < 1e-4);
        assert!((of(&[0.6, 0.8], &[-0.6, -0.8]).unwrap() + 1.0).abs() < 1e-4);
        assert!(of(&[1.0, 0.0], &[0.0, 1.0]).unwrap().abs() < 1e-4);
        assert_eq!(of(&[1.0], &[0.0, 1.0]), None);
    }
}

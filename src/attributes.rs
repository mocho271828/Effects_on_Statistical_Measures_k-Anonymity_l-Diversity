use serde::Serialize;

/// 同じ集団の免許証の有無とメールアドレスの保有数を、各属性の値ごとに数える。
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize)]
pub struct AttributeCounts {
    pub license: [u32; 2],
    pub email: [u32; 5],
}

impl AttributeCounts {
    pub fn observe(&mut self, has_license: u8, email_count: u8) {
        self.license[usize::from(has_license)] += 1;
        self.email[usize::from(email_count)] += 1;
    }

    pub fn merge(&mut self, other: &Self) {
        for (total, count) in self.license.iter_mut().zip(other.license) {
            *total += count;
        }
        for (total, count) in self.email.iter_mut().zip(other.email) {
            *total += count;
        }
    }
}

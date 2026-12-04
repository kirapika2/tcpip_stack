// チェックサム
/// 16ビットチェックサムを計算する
pub fn cksum16(data: &[u8], init: u32) -> u16 {
    let mut sum = init;

    let mut i = 0;
    while i + 1 < data.len() {
        // 2 バイトずつ加算
        sum += u16::from_be_bytes([data[i], data[i + 1]]) as u32;
        i += 2;
    }
    // 奇数バイトが残っている場合
    if i < data.len() {
        sum += (data[i] as u32) << 8; // ビッグエンディアンとして読み取る
    }

    // 16 ビットずつ折り返して加算
    while (sum >> 16) != 0 {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    !(sum as u16) // 1 の補数を返す
}

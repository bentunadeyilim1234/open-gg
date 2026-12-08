fn main() {
    let Some(h) = ogg_hid::Headset::open() else { println!("no Arctis Nova 5 found"); return };
    println!("{}", h.product);
    println!("status:   {:?}", h.status());
    println!("settings: {:?}", h.settings());
}

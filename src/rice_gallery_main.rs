#[rustfmt::skip]
mod rice_gallery;

fn main() {
    if let Err(error) = rice_gallery::run() {
        eprintln!("rice-gallery: {error}");
        std::process::exit(1);
    }
}

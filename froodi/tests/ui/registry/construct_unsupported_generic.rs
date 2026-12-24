use froodi::macros_utils::typed::Construct as _;

// A type of our own: for one of std the compiler quotes its source where `rust-src` is installed.
struct Values<T>(T);

#[derive(froodi::Construct)]
struct Bad<T> {
    values: Values<T>,
}

fn main() {
    let _ = Bad::<u32>::instantiator();
}

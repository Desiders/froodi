use froodi::macros_utils::typed::Construct as _;

#[derive(froodi::Construct)]
struct Bad<T> {
    values: Vec<T>,
}

fn main() {
    let _ = Bad::<u32>::instantiator();
}

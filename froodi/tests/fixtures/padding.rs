macro_rules! padding {
    () => { froodi::registry! { provide(App, || Ok::<_, InstantiateErrorKind>(())) } };
    (x $($rest:tt)*) => {
        froodi::registry! { extend(padding!($($rest)*), padding!($($rest)*)) }
    };
}

macro_rules! padding_1023 {
    () => {
        froodi::registry! {
            extend(
                padding!(x x x x x x x x x), padding!(x x x x x x x x),
                padding!(x x x x x x x), padding!(x x x x x x), padding!(x x x x x),
                padding!(x x x x), padding!(x x x), padding!(x x), padding!(x), padding!(),
            )
        }
    };
}

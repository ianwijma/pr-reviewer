pub fn hello() -> &'static str {
    "hello from core"
}

#[cfg(test)]
mod tests {
    #[test]
    fn hello_works() {
        assert_eq!(super::hello(), "hello from core");
    }
}

fn main() {
    for path in std::env::args().skip(1) {
        let source = std::fs::read_to_string(&path).unwrap();
        println!(
            "{}\n",
            tokwisp_context::render_outline(
                path.as_ref(),
                &tokwisp_context::outline(path.as_ref(), &source)
            )
        );
    }
}

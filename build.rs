fn main() {
    #[cfg(windows)]
    embed_resource::compile("wxtray.rc", embed_resource::NONE);
}

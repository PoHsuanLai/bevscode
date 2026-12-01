use bevy_lsp_macros::LspDispatch;

#[derive(LspDispatch)]
enum E {
    #[reply(foo)]
    Args(u32),
}

fn main() {}

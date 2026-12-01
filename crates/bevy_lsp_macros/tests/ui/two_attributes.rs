use bevy_lsp_macros::LspDispatch;

#[derive(LspDispatch)]
enum E {
    #[broadcast]
    #[reply]
    Both(u32),
}

fn main() {}

use bevy_lsp_macros::LspDispatch;

#[derive(LspDispatch)]
enum E {
    Forgot(u32),
}

fn main() {}

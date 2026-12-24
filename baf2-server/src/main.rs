fn main() {
    horizon_mod_host::exit_if_compile_child();
    horizon_guest_stack::run_main(|| {
        let startup = horizon_client::entry::prepare();
        horizon_mod_host::main_with(
            horizon_baf2_server::native_mod_entries(),
            &[],
            horizon_baf2_server::BUILT,
            startup,
        );
    });
}

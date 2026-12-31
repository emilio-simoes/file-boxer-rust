use clap::CommandFactory;

use crate::arguments::Arguments;

#[test]
fn the_definition_of_the_arguments_is_valid() {
    Arguments::command().debug_assert();
}

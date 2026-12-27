//! The list of the `MoveStore` contract's cases, which `move_store_contract!` runs.

/// The contract's cases, for `move_store_contract` alone: `$how` is how each makes its store.
#[doc(hidden)]
#[macro_export]
macro_rules! __move_store_cases {
    ($($how:tt)*) => {
        mod move_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(move_store; $($how)*;
                books_a_move_only_of_an_app_placed_where_it_leaves,
                books_one_move_of_an_app_and_one_per_server_at_a_time,
                books_the_next_move_once_the_last_app_runs_on_its_target,
                books_onto_an_active_server_of_the_moves_team_alone,
                books_onto_a_server_labelled_for_the_app_alone,
                advances_only_as_the_table_allows, takes_text_whatever_a_program_put_in_it,
                records_why_a_move_was_cancelled, switches_the_placement_with_the_move_in_one_step,
                records_when_the_names_moved_once, leads_a_switched_move_once,
                leads_a_started_move_and_keeps_when_to_its_end, leads_no_move_before_its_switch,
                leads_no_move_that_is_done_or_was_never_booked,
                retires_no_server_a_move_in_flight_leaves_or_takes,
                lists_the_moves_off_a_server_over_or_not_newest_first,
                lists_a_teams_moves_in_flight_and_no_other_teams,
                finds_the_last_move_of_each_production_off_a_server,
                books_a_move_that_evens_out_while_the_pool_is_as_seen,
                books_no_move_that_evens_out_once_a_server_changed,
                books_a_move_that_evens_out_beside_what_spreads_set_aside,
                books_no_move_that_evens_out_while_the_team_has_one_under_way,
                books_no_move_that_evens_out_of_an_app_that_rests,
                of_two_control_planes_that_even_out_at_once_one_books,
                finds_the_last_move_of_an_app_over_or_not,
                fails_an_app_over_from_a_quiet_server_once,
                fails_over_only_from_a_server_whose_agent_is_quiet,
                fails_over_onto_a_calling_active_server_of_the_same_team_alone,
                fails_over_onto_room_left_beside_a_servers_apps_and_bookings,
                a_server_that_has_not_said_its_memory_has_room_for_any_app,
                fails_over_no_app_while_a_move_of_it_holds_room,
                fails_over_an_app_whose_move_switched_onto_the_failed_server_and_ends_it,
                fails_over_an_app_whose_move_already_runs_where_it_failed,
                fails_over_an_app_leaving_its_finished_move_as_it_was,
                of_two_apps_failing_over_onto_room_for_one_one_lands,
                books_no_move_that_no_longer_fits_its_target,
                counts_placements_bookings_and_spreads_as_taken_when_it_places_and_books,
                books_onto_a_server_that_has_not_said_its_memory,
                books_only_what_the_app_needs_on_the_target,
                a_switch_sets_aside_what_was_booked_and_a_cancel_nothing, the_figure_it_had_leaves_a_deploy_its_own,
                fails_an_app_over_with_the_figure_it_is_told, what_does_not_land_leaves_the_say_as_it_was,
                another_figure_is_kept_with_the_deploy_that_has_the_say, another_figure_gives_nobody_the_say,
                fails_no_app_over_whose_figure_changed_since_it_was_planned,
                a_serving_spreads_room_is_free_for_the_figure_that_takes_its_place,
                books_no_move_for_memory_of_an_app_that_left_since,
                books_a_move_for_memory_only_with_more_than_is_set_aside_by_then,
                books_no_move_for_memory_once_the_targets_room_is_gone,
                books_no_move_for_memory_onto_an_agent_that_takes_no_figures,
                a_switch_for_memory_sets_aside_what_was_booked_and_a_cancel_nothing,
                a_repeated_report_gives_nothing_back_after_a_switch_for_memory,
                lists_an_apps_moves_for_memory_by_when_they_were_cancelled,
                lists_no_other_move_as_cancelled_for_memory,
                records_who_drains_a_server_until_it_takes_apps_again,
                a_person_takes_the_autoscalers_drain_over,
                the_autoscaler_ends_its_own_drain_and_no_persons,
                the_autoscaler_drains_no_server_an_app_leaves_for_memory,
                a_person_drains_a_server_an_app_leaves_for_memory,
                books_a_move_of_a_drain_only_while_the_server_drains_for_its_cause);
        }
    };
}

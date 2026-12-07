
    let collected: Vec<&WorldInfoEntry> = active.into_iter().map(|idx| &entries[idx]).collect();
    timed.record(
        entries,
        &newly_activated,
        settings
            .world_info_timing
            .after_len
            .max(settings.world.world_info_timing.current_len),
    );
    collected
}
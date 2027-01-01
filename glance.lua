-- Pomeveil Aria Glance
hl.window_rule({
    name = "aria-glance",
    match = { title = "^Aria Glance$" },
    float = true,
    border_size = 0,
    move = "min(cursor_x+14,monitor_w-window_w-8) min(cursor_y+16,monitor_h-590)",
})
hl.bind("SUPER + A", hl.dsp.exec_cmd("~/.local/bin/pomeveil --action glance"), { description = "Aria Glance" })

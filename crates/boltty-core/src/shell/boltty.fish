# Boltty's addition for fish, started as: fish --init-command 'source <this file>'
# fish 4 writes its own OSC 133 prompt marks. Before each prompt this adds one mark of Boltty's that says whether
# Ctrl+R still runs fish's own history search (ctrl_r=default) or something the user or a tool bound to it
# (ctrl_r=bound), so the window hands Ctrl+R to fish instead of opening its own history panel, and the prompt's
# number (n=PID.COUNT). Only builtins run here, so nothing forks at a prompt.
if not set -q __boltty_loaded
    set -g __boltty_loaded 1
    set -g __boltty_prompt_n 0
    function __boltty_ctrl_r --on-event fish_prompt
        set -l state default
        # `bind ctrl-r` lists the binding of every mode; fish's own are marked --preset.
        for line in (bind ctrl-r 2>/dev/null)
            if not string match -q -- '*--preset*' $line
                set state bound
            else if not string match -qr -- 'history-pager|history-search-backward' $line
                set state bound
            end
        end
        set -g __boltty_prompt_n (math $__boltty_prompt_n + 1)
        printf '\e]133;A;ctrl_r=%s;n=%s.%s\a' $state $fish_pid $__boltty_prompt_n
    end
end

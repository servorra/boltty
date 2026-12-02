# Boltty's shell integration for bash, started as: bash --init-file <this file> -i
# It reads the system's /etc/bash.bashrc and ~/.bashrc as bash itself would (--init-file skips the first, which
# loads bash-completion on Arch), then adds OSC 133 prompt marks (A, B before the
# command, C as it starts, D;status after it) and OSC 7 folder reports. With the window's
# command input in editor mode the prompt prints only the marks; in classic mode the
# user's own PS1 is printed between them. The A mark also says whether Ctrl+R still runs readline's
# reverse-search-history (ctrl_r=default) or something else the user or a tool bound to it (ctrl_r=bound): the window
# then hands Ctrl+R to the shell instead of opening its own history panel. Nothing here forks at a prompt.
#
# A bash started inside a pane (a nested shell) gets the marks too when ~/.bashrc holds
#   [ -n "$BOLTTY_SHELL_DIR" ] && . "$BOLTTY_SHELL_DIR/boltty.bash"
# The guard below makes that line safe: the pane's own bash reaches it while this file reads ~/.bashrc, and a shell
# that sources ~/.bashrc again reaches it a second time; neither loads the marks twice.
if [[ -n ${__boltty_loaded-} || -n ${__boltty_reading_rc-} ]]; then return 0; fi
# Started as the init file (nothing sourced this file): read the files bash itself would have. Sourced from an rc
# file, bash has read them already.
if (( ${#BASH_SOURCE[@]} == 1 )); then
    __boltty_reading_rc=1
    if [[ -r /etc/bash.bashrc ]]; then . /etc/bash.bashrc; fi
    if [[ -r ~/.bashrc ]]; then . ~/.bashrc; fi
    unset __boltty_reading_rc
fi
if [[ -n ${BOLTTY_SHELL_DIR-} ]] && (( BASH_VERSINFO[0] > 4 || (BASH_VERSINFO[0] == 4 && BASH_VERSINFO[1] >= 4) )); then
__boltty_loaded=1
# Shells started from this one find the integration through these.
export BOLTTY_SHELL_DIR BOLTTY_TAB
__boltty_osc7() {
    local LC_ALL=C p=$PWD out= c i
    for (( i = 0; i < ${#p}; i++ )); do
        c=${p:i:1}
        case $c in
            [A-Za-z0-9/._~-]) out+=$c ;;
            *) printf -v c '%%%02X' "'$c"; out+=$c ;;
        esac
    done
    printf '\e]7;file://%s%s\a' "${HOSTNAME-}" "$out"
}
# D closes a command this shell started (its C), never a prompt with none: not the first prompt, not an empty line.
# In a nested bash, a D at its first prompt would close the outer command it runs in.
__boltty_precmd() {
    local s=$?
    if [[ -n ${__boltty_ran-} ]]; then
        printf '\e]133;D;%s\a' "$s"
        __boltty_ran=
    fi
    __boltty_osc7
    return $s
}
__boltty_prompt() {
    local s=$?
    # The user (or a prompt theme) changed PS1 since the last prompt: keep theirs.
    [[ $PS1 != "${__boltty_ps1-}" ]] && __boltty_user_ps1=$PS1
    # `bind -q` names every key sequence that runs the function; its output goes through a file, as capturing it
    # would fork.
    local keys=$BOLTTY_SHELL_DIR/keys-$BOLTTY_TAB line= ctrl_r=bound
    if bind -q reverse-search-history >"$keys" 2>/dev/null; then IFS= read -r line <"$keys"; fi
    [[ $line == *'"\C-r"'* ]] && ctrl_r=default
    # Each prompt gets its own number (this shell's PID and a count), so a prompt readline draws again after a
    # `bind -x` reads as the same prompt, not a new one.
    (( ++__boltty_prompt_n ))
    local marks="redraw=1;ctrl_r=$ctrl_r;n=$$.$__boltty_prompt_n"
    if [[ -e $BOLTTY_SHELL_DIR/mode-$BOLTTY_TAB ]]; then
        __boltty_ps1='\[\e]133;A;'"$marks"'\a\e]133;B\a\]'
    else
        __boltty_ps1='\[\e]133;A;'"$marks"'\a\]'"${__boltty_user_ps1-}"'\[\e]133;B\a\]'
    fi
    PS1=$__boltty_ps1
    [[ ${PROMPT_COMMAND[0]} == __boltty_precmd ]] || PROMPT_COMMAND=(__boltty_precmd "${PROMPT_COMMAND[@]}")
    [[ $PS0 == *$'\e]133;C\a'* ]] || PS0=$__boltty_ps0"${PS0-}"
    # With promptvars off PS0 is printed as written, so it cannot set the flag: a plain C, and a D at every prompt.
    if ! shopt -q promptvars; then
        PS0=${PS0//"$__boltty_ps0"/$'\e]133;C\a'}
        __boltty_ran=1
    fi
    return $s
}
if [[ "$(declare -p PROMPT_COMMAND 2>/dev/null)" == "declare -a"* ]]; then
    PROMPT_COMMAND=(__boltty_precmd "${PROMPT_COMMAND[@]}" __boltty_prompt)
elif (( BASH_VERSINFO[0] > 5 || (BASH_VERSINFO[0] == 5 && BASH_VERSINFO[1] >= 1) )); then
    PROMPT_COMMAND=(__boltty_precmd ${PROMPT_COMMAND:+"$PROMPT_COMMAND"} __boltty_prompt)
else
    PROMPT_COMMAND="__boltty_precmd${PROMPT_COMMAND:+; $PROMPT_COMMAND}; __boltty_prompt"
fi
# C as a command starts. Expanding PS0 also sets __boltty_ran (the index of an element of an array that is never set:
# it expands to nothing), so the next precmd knows a command ran, without a fork.
# shellcheck disable=SC2016  # expanded by bash each time it prints PS0, not here
__boltty_ps0=$'\e]133;C\a''${__boltty_never[__boltty_ran=1]}'
PS0=$__boltty_ps0"${PS0-}"
bind 'set enable-bracketed-paste on' 2>/dev/null
fi

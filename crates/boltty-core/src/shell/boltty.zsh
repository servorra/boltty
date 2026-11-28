# Boltty's prompt marks for zsh: OSC 133 A, B around the prompt, C before a command runs,
# D;status after it, and OSC 7 folder reports. In editor mode the prompt is the marks only.
if [[ -z ${__boltty_loaded-} ]]; then
typeset -g __boltty_loaded=1 __boltty_ps1= __boltty_user_ps1= __boltty_user_rps1= __boltty_user_sp=0 __boltty_ran=0
[[ -o prompt_sp ]] && __boltty_user_sp=1
__boltty_osc7() {
    emulate -L zsh
    setopt extendedglob
    local LC_ALL=C
    print -rn -- $'\e]7;file://'"${HOST-}${PWD//(#m)[^A-Za-z0-9\/._~-]/%${(l:2::0:)$(( [##16] #MATCH ))}}"$'\a'
}
# D closes a command this shell ran: none before its first prompt, so a zsh started inside a pane's command leaves
# that command open (Boltty reads the inner prompts as a nested shell's).
__boltty_precmd() {
    local s=$?
    (( __boltty_ran )) && print -rn -- $'\e]133;D;'"$s"$'\a'
    __boltty_ran=0
    __boltty_osc7
    return $s
}
__boltty_preexec() { __boltty_ran=1; print -rn -- $'\e]133;C\a' }
__boltty_prompt() {
    local s=$?
    if [[ $PS1 != "$__boltty_ps1" ]]; then __boltty_user_ps1=$PS1; __boltty_user_rps1=${RPS1-}; fi
    if [[ -e $BOLTTY_SHELL_DIR/mode-$BOLTTY_TAB ]]; then
        __boltty_ps1=$'%{\e]133;A\a\e]133;B\a%}'
        RPS1=
        # zsh prints PROMPT_SP's mark before precmd, so before D: it would end every block's output.
        unsetopt prompt_sp
    else
        __boltty_ps1=$'%{\e]133;A\a%}'"$__boltty_user_ps1"$'%{\e]133;B\a%}'
        RPS1=$__boltty_user_rps1
        (( __boltty_user_sp )) && setopt prompt_sp
    fi
    PS1=$__boltty_ps1
    (( ${precmd_functions[(I)__boltty_precmd]} == 1 )) || precmd_functions=(__boltty_precmd ${precmd_functions:#__boltty_precmd})
    return $s
}
typeset -ga precmd_functions preexec_functions
precmd_functions=(__boltty_precmd $precmd_functions __boltty_prompt)
preexec_functions+=(__boltty_preexec)
fi

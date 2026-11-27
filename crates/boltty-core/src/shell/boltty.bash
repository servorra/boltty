# Boltty's shell integration for bash, started as: bash --init-file <this file> -i
# It reads the system's /etc/bash.bashrc and ~/.bashrc as bash itself would (--init-file skips the first, which
# loads bash-completion on Arch), then adds OSC 133 prompt marks (A, B before the
# command, C as it starts, D;status after it) and OSC 7 folder reports. With the window's
# command input in editor mode the prompt prints only the marks; in classic mode the
# user's own PS1 is printed between them. Nothing here forks at a prompt.
if [[ -r /etc/bash.bashrc ]]; then . /etc/bash.bashrc; fi
if [[ -r ~/.bashrc ]]; then . ~/.bashrc; fi
if [[ -z ${__boltty_loaded-} && -n ${BOLTTY_SHELL_DIR-} ]] && (( BASH_VERSINFO[0] > 4 || (BASH_VERSINFO[0] == 4 && BASH_VERSINFO[1] >= 4) )); then
__boltty_loaded=1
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
__boltty_precmd() {
    local s=$?
    printf '\e]133;D;%s\a' "$s"
    __boltty_osc7
    return $s
}
__boltty_prompt() {
    local s=$?
    # The user (or a prompt theme) changed PS1 since the last prompt: keep theirs.
    [[ $PS1 != "${__boltty_ps1-}" ]] && __boltty_user_ps1=$PS1
    if [[ -e $BOLTTY_SHELL_DIR/mode-$BOLTTY_TAB ]]; then
        __boltty_ps1='\[\e]133;A;redraw=1\a\e]133;B\a\]'
    else
        __boltty_ps1='\[\e]133;A;redraw=1\a\]'"${__boltty_user_ps1-}"'\[\e]133;B\a\]'
    fi
    PS1=$__boltty_ps1
    [[ ${PROMPT_COMMAND[0]} == __boltty_precmd ]] || PROMPT_COMMAND=(__boltty_precmd "${PROMPT_COMMAND[@]}")
    [[ $PS0 == *$'\e]133;C\a'* ]] || PS0=$'\e]133;C\a'"${PS0-}"
    return $s
}
if [[ "$(declare -p PROMPT_COMMAND 2>/dev/null)" == "declare -a"* ]]; then
    PROMPT_COMMAND=(__boltty_precmd "${PROMPT_COMMAND[@]}" __boltty_prompt)
elif (( BASH_VERSINFO[0] > 5 || (BASH_VERSINFO[0] == 5 && BASH_VERSINFO[1] >= 1) )); then
    PROMPT_COMMAND=(__boltty_precmd ${PROMPT_COMMAND:+"$PROMPT_COMMAND"} __boltty_prompt)
else
    PROMPT_COMMAND="__boltty_precmd${PROMPT_COMMAND:+; $PROMPT_COMMAND}; __boltty_prompt"
fi
PS0=$'\e]133;C\a'"${PS0-}"
bind 'set enable-bracketed-paste on' 2>/dev/null
fi

//! Embedded hand-written shell completion scripts for the `pascaloxide`
//! CLI (PLAN.md §2). No external dependencies: the scripts are string
//! constants printed verbatim by `pascaloxide completions <shell>`.

/// Return the embedded completion script for `shell` (`bash`, `zsh`, `fish`),
/// or `None` for an unknown shell.
pub fn script(shell: &str) -> Option<&'static str> {
    match shell {
        "bash" => Some(BASH),
        "zsh" => Some(ZSH),
        "fish" => Some(FISH),
        _ => None,
    }
}

const BASH: &str = r#"# bash completion for pascaloxide
# install: pascaloxide completions bash >> ~/.bashrc
_pascaloxide() {
    local cur subcommands flags
    COMPREPLY=()
    cur="${COMP_WORDS[COMP_CWORD]}"
    subcommands="completions format check lint"
    flags="-h --help --info"

    if [[ ${COMP_CWORD} -eq 1 ]]; then
        # first word: a subcommand or a flag
        COMPREPLY=($(compgen -W "${subcommands} ${flags}" -- "${cur}"))
        return 0
    fi

    case "${COMP_WORDS[1]}" in
        completions)
            COMPREPLY=($(compgen -W "bash zsh fish" -- "${cur}"))
            ;;
        format|check|lint)
            if [[ "${cur}" == -* ]]; then
                COMPREPLY=($(compgen -W "${flags}" -- "${cur}"))
            else
                COMPREPLY=($(compgen -f -- "${cur}"))
            fi
            ;;
        *)
            COMPREPLY=($(compgen -W "${flags}" -- "${cur}"))
            ;;
    esac
    return 0
}
complete -F _pascaloxide pascaloxide
"#;

const ZSH: &str = r#"#compdef pascaloxide
# zsh completion for pascaloxide
# install: pascaloxide completions zsh > _pascaloxide  (put it in a directory in $fpath)

_pascaloxide() {
    local curcontext="$curcontext" state line
    typeset -A opt_args

    _arguments -C \
        '(-h --help)'{-h,--help}'[print help]' \
        '--info[print env vars, initializationOptions defaults, computed capabilities]' \
        '1:subcommand:->subcommand' \
        '*::args:->args'

    case "$state" in
        subcommand)
            local -a subcommands
            subcommands=(
                'completions:print an embedded shell completion script (bash, zsh or fish)'
                'format:print each file minimally formatted to stdout'
                'check:syntax-check files, errors as <file>(<line>,<col>) : <msg> on stderr'
                'lint:lint files (not implemented yet)'
            )
            _describe -t commands 'pascaloxide subcommand' subcommands
            ;;
        args)
            case "$line[1]" in
                completions)
                    _values 'shell' bash zsh fish
                    ;;
                format|check|lint)
                    _files
                    ;;
            esac
            ;;
    esac
}

_pascaloxide "$@"
"#;

const FISH: &str = r#"# fish completion for pascaloxide
# install: pascaloxide completions fish > ~/.config/fish/completions/pascaloxide.fish

# flags
complete -c pascaloxide -s h -l help -d 'print help'
complete -c pascaloxide -l info -d 'print env vars, initializationOptions defaults, computed capabilities'

# subcommands
complete -c pascaloxide -n '__fish_use_subcommand' -f -a completions -d 'print an embedded shell completion script (bash, zsh or fish)'
complete -c pascaloxide -n '__fish_use_subcommand' -f -a format -d 'print each file minimally formatted to stdout'
complete -c pascaloxide -n '__fish_use_subcommand' -f -a check -d 'syntax-check files, errors on stderr'
complete -c pascaloxide -n '__fish_use_subcommand' -f -a lint -d 'lint files (not implemented yet)'

# completions takes a shell argument
complete -c pascaloxide -n '__fish_seen_subcommand_from completions' -f -a 'bash zsh fish' -d 'shell'
"#;

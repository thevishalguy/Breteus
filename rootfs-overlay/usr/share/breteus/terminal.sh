# Colours for Breteus Terminal, sourced by interactive bash and zsh: commands white, output green, errors red.
# The terminal's own text colour is green, so only the command line and stderr need anything here.
[ "${TERM_PROGRAM-}" = breteus-terminal ] || return 0

# Unset, so that a tmux or an editor started from here does not send its errors to this window.
_breteus_err=${BRETEUS_STDERR-}
unset BRETEUS_STDERR
[ -w "$_breteus_err" ] || _breteus_err=

# End of the white command line. The first sequence marks the start of the output for the terminal.
_breteus_before() {
  printf '\033]133;C\033\\\r\033[0m' >/dev/tty
  [ -n "$_breteus_err" ] || return 0
  # These report normal progress on stderr; the terminal then marks only the lines that sound like an error.
  case " ${1-$(HISTTIMEFORMAT= history 1)} " in
    *[\ /]git\ *|*[\ /]curl\ *|*[\ /]wget\ *|*[\ /]cargo\ *|*[\ /]rustup\ *|*[\ /]docker\ *|*[\ /]podman\ *|*[\ /]npm\ *|*[\ /]npx\ *|*[\ /]yarn\ *|*[\ /]pip*\ *|*[\ /]ffmpeg\ *|*[\ /]rsync\ *|*[\ /]dd\ *) printf '\002' >"$_breteus_err";;
  esac
  exec 2>"$_breteus_err"
}
_breteus_after() {
  local code=$? answer
  if [ -n "$_breteus_err" ]; then
    exec 2>/dev/tty
    # Wait until the terminal has shown every error, so that none lands behind the prompt.
    printf '\001' >"$_breteus_err" && IFS= read -r -t 0.3 answer <"$_breteus_err"
  fi
  return "$code"
}

# Full-screen programs draw their own page: neutral text for them, green again afterwards.
_breteus_plain() {
  local code
  printf '\033]10;#F2EFE9\007'
  command "$@"
  code=$?
  printf '\033]110\007'
  return "$code"
}
for _breteus_name in vi vim nvim nano less more man htop top btop mc ssh tmux screen; do
  eval "$_breteus_name() { _breteus_plain $_breteus_name \"\$@\"; }"
done
unset _breteus_name

if [ -n "${BASH_VERSION-}" ]; then
  PS1="$PS1"'\[\e[0;97m\]'
  PS2='\[\e[0;97m\]> '
  # ${ …; } runs in this shell, so the redirection stays for the command. Bash prints PS0 itself to stderr, so it holds nothing else.
  PS0='${ _breteus_before; }'
  PROMPT_COMMAND=(_breteus_after "${PROMPT_COMMAND[@]}")
elif [ -n "${ZSH_VERSION-}" ]; then
  PS1="$PS1"'%{%F{15}%}'
  zle_highlight=(default:fg=15)
  preexec_functions=(_breteus_before)
  precmd_functions=(_breteus_after $precmd_functions)
fi
return 0

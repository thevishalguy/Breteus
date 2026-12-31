HISTFILE=~/.zsh_history HISTSIZE=10000 SAVEHIST=10000
setopt hist_ignore_all_dups share_history
bindkey -e
autoload -Uz compinit && compinit
PROMPT='%F{yellow}■%f %B%~%b %# '
alias ls='ls --color=auto' ll='ls -lah' grep='grep --color=auto'
[ -r /etc/profile.d/vte-2.91.sh ] && . /etc/profile.d/vte-2.91.sh
[ -r /usr/share/breteus/terminal.sh ] && . /usr/share/breteus/terminal.sh
true

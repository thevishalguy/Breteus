# ~/.bashrc: read by interactive shells.
case $- in *i*) ;; *) return;; esac
HISTCONTROL=ignoreboth HISTSIZE=10000 HISTFILESIZE=20000
shopt -s histappend checkwinsize
PS1='\[\e[1;33m\]■\[\e[0m\] \[\e[1m\]\w\[\e[0m\] \$ '
case $TERM in xterm*) PS1="\[\e]0;\w\a\]$PS1";; esac
eval "$(dircolors -b)"
alias ls='ls --color=auto' ll='ls -lah' grep='grep --color=auto'
[ -r /usr/share/bash-completion/bash_completion ] && . /usr/share/bash-completion/bash_completion
[ -r ~/.bash_aliases ] && . ~/.bash_aliases
[ -r /etc/profile.d/vte-2.91.sh ] && . /etc/profile.d/vte-2.91.sh
[ -r /usr/share/breteus/terminal.sh ] && . /usr/share/breteus/terminal.sh
true

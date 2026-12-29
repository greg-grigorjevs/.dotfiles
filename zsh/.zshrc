# Homebrew environment without launching brew on every shell startup.
# PATH is set below with the other executable paths.
export HOMEBREW_PREFIX="/opt/homebrew"
export HOMEBREW_CELLAR="$HOMEBREW_PREFIX/Cellar"
export HOMEBREW_REPOSITORY="$HOMEBREW_PREFIX"
fpath=("$HOMEBREW_PREFIX/share/zsh/site-functions" $fpath)
if [[ -n ${MANPATH:-} ]]; then
  export MANPATH="${MANPATH%"${MANPATH##*[!:]}"}"
  export MANPATH=":${MANPATH#"${MANPATH%%[!:]*}"}"
fi
export INFOPATH="$HOMEBREW_PREFIX/share/info:${INFOPATH:-}"

# You may need to manually set your language environment
 export LANG=en_US.UTF-8
export EDITOR='nvim'

# custom bindings
bindkey -s ^f "tmux_sessionizer\n"
_fzf_nvim() {
  local file
  file=$(find . -type f | fzf) || return
  [[ -n "$file" ]] && nvim -- "$file"
}
zle -N _fzf_nvim
bindkey '^[f' _fzf_nvim
bindkey '^[[1;3D' backward-word
bindkey '^[[1;3C' forward-word

# Aliases
alias zshconf="nvim ~/.zshrc"
alias vimconf="nvim ~/.config/nvim"
alias kittyconfig="nvim ~/.config/kitty/kitty.conf"
alias reload="source ~/.zshrc"
alias tmuxconf="nvim ~/.tmux.conf"
alias c="clear"
alias v="nvim"
alias ag="agy"
alias lg="lazygit"
alias zl="zlib search"
alias zh="zbx-hub"
alias op="opencode"
alias pa="php artisan"
alias pat="php artisan test"
alias patf="php artisan test --filter"
alias dotfiles="cd ~/.dotfiles && nvim . -c 'lua require(\"fff\").find_files()'"
alias copyhistory="fc -ln 0 | fzf --tac --no-sort | tr -d \\\n | pbcopy"
alias kanataon="tmux new-session -ds kanata 'sudo ~/.nix-profile/bin/kanata --cfg ~/.dotfiles/kmonad/kanata.kbd'"
alias kanataoff="tmux kill-session -t kanata"
# alias kanataon="sudo launchctl start org.nixos.kanata"
# alias kanataoff="sudo launchctl stop org.nixos.kanata"
alias kanatacheck="kanata --cfg ~/.dotfiles/kmonad/kanata.kbd --check"

alias kanatarestart="kanataoff && kanataon"

# Functions
nixrebuild() {
    local full=0
    if [[ "${1-}" == "--full" ]]; then
        full=1
        shift
    fi
    if (( full )); then
        sudo /run/current-system/sw/bin/darwin-rebuild switch --flake ~/.dotfiles/nix#default --impure || return $?
    fi
    home-manager switch --flake ~/.dotfiles/nix#default --impure "$@"
}
macrebuild() {
    local root
    root=$(git rev-parse --show-toplevel 2>/dev/null || pwd)
    if [[ -x "$root/scripts/bundle.sh" ]]; then
        "$root/scripts/bundle.sh" --run "$@"
    elif [[ -x "$root/scripts/build-app.sh" ]]; then
        "$root/scripts/build-app.sh" --run "$@"
    else
        print -u2 "No executable scripts/bundle.sh or scripts/build-app.sh found in $root"
        return 1
    fi
}
gswf() {
    # use git branch --all to dislay all branches
    git switch "$(git branch  | fzf --tac | tr -d '[:space:]')"
}

#Create directory/ies and cd into it in one command
mkcd() {
    mkdir -p "$1" && cd "$1"
}

jvac() {
    javac $1.java && java $1 ;
}

pal() {
  selected_command=$(pa list --raw | awk '{print $1}' | fzf)
  print -z -- "pa $selected_command"
}

# wrapper around yazi. use this to change the cwd on exit
function yy() {
	local tmp="$(mktemp -t "yazi-cwd.XXXXXX")"
	yazi "$@" --cwd-file="$tmp"
	if cwd="$(cat -- "$tmp")" && [ -n "$cwd" ] && [ "$cwd" != "$PWD" ]; then
		cd -- "$cwd"
	fi
	rm -f -- "$tmp"
}

function tcd() {
  if (( $# != 1 )); then
    print -u2 'Usage: tcd <directory>'
    return 2
  fi

  local path name
  path=$(realpath -- "$1") || return
  if [[ ! -d $path ]]; then
    print -u2 "tcd: not a directory: $1"
    return 1
  fi

  name=${path:t}
  # Dots in tmux target names are interpreted as window/pane separators.
  name=${name//./_}

  if ! tmux has-session -t "=$name" 2>/dev/null; then
    tmux new-session -d -s "$name" -c "$path" || return
  fi

  if [[ -n ${TMUX:-} ]]; then
    tmux switch-client -t "=$name"
  else
    tmux attach-session -t "=$name"
  fi
}

function rename-worktree() {
  emulate -L zsh
  local name prefix='' suffix='' root current relative destination branch
  local rename_branch=0

  if [[ $# == 0 || $1 == --help || $1 == -h ]]; then
    print 'Usage: rename-worktree [--branch] <new-name>'
    print '       rename-worktree [--branch] [--prefix <text>] [--suffix <text>]'
    print '       --affix is an alias for --suffix.'
    print '       --branch also renames the local branch to the resulting directory name.'
    [[ $# != 0 ]]
    return
  fi

  while (( $# )); do
      case $1 in
        --branch)
          rename_branch=1
          shift
          ;;
        --prefix|--suffix|--affix)
          if (( $# < 2 )); then
            print -u2 -- "rename-worktree: missing value for $1"
            return 2
          fi
          if [[ $1 == --prefix ]]; then
            prefix=$2
          else
            suffix=$2
          fi
          shift 2
          ;;
        *)
          if [[ $1 == -* || -n $name ]]; then
            print -u2 -- "rename-worktree: unexpected argument: $1"
            return 2
          fi
          name=$1
          shift
          ;;
      esac
  done

  if [[ -n $name && ( -n $prefix || -n $suffix ) ]]; then
    print -u2 'rename-worktree: use either a new name or prefix/suffix options'
    return 2
  fi

  root=$(git rev-parse --show-toplevel) || return
  root=${root:A}
  if [[ ! -f $root/.git ]]; then
    print -u2 'rename-worktree: only linked worktrees can be renamed'
    return 1
  fi
  name=${name:-${prefix}${root:t}${suffix}}
  if [[ -z $name || $name == . || $name == .. || $name == */* ]]; then
    print -u2 'rename-worktree: name must be a single directory name'
    return 2
  fi

  destination=${root:h}/$name
  if [[ $destination != $root && ( -e $destination || -L $destination ) ]]; then
    print -u2 -- "rename-worktree: destination already exists: $destination"
    return 1
  fi
  if (( rename_branch )); then
    branch=$(git -C "$root" symbolic-ref --quiet --short HEAD) || {
      print -u2 'rename-worktree: cannot rename a branch in detached HEAD state'
      return 1
    }
    git check-ref-format --branch "$name" >/dev/null || return
    if [[ $branch != $name ]] && git -C "$root" show-ref --verify --quiet "refs/heads/$name"; then
      print -u2 -- "rename-worktree: branch already exists: $name"
      return 1
    fi
  fi
  current=$(pwd -P) || return
  relative=${current#"$root"}
  if [[ $destination != $root ]]; then
    git -C "$root" worktree move -- "$root" "$destination" || return
    cd -- "$destination$relative" || return
  fi
  if (( rename_branch )) && [[ $branch != $name ]]; then
    git -C "$destination" branch -m -- "$name" || {
      print -u2 -- "rename-worktree: directory is at $destination, but branch rename failed"
      return 1
    }
  fi
  return 0
}

function new-project() {
  emulate -L zsh
  local mac_app=0
  local name=""

  while (( $# > 0 )); do
    case $1 in
      --mac)
        mac_app=1
        shift
        ;;
      -h|--help)
        print 'Usage: new-project [--mac] <name>'
        return 0
        ;;
      --)
        shift
        break
        ;;
      -*)
        print -u2 "Unknown option: $1"
        print -u2 'Usage: new-project [--mac] <name>'
        return 2
        ;;
      *)
        if [[ -n $name ]]; then
          print -u2 'Usage: new-project [--mac] <name>'
          return 2
        fi
        name=$1
        shift
        ;;
    esac
  done

  if (( $# > 0 )); then
    if [[ -n $name || $# -ne 1 ]]; then
      print -u2 'Usage: new-project [--mac] <name>'
      return 2
    fi
    name=$1
  fi

  if [[ -z $name || $name == . || $name == .. || $name == */* ]]; then
    print -u2 'Usage: new-project [--mac] <name>'
    return 2
  fi

  local dir="$HOME/dev/$name"
  local label=${name//./_}
  local herdr=${HERDR_BIN_PATH:-herdr}
  local rex=""
  if [[ -n ${REX_BIN_DIR:-} && -x "${REX_BIN_DIR}/rex" ]]; then
    rex="${REX_BIN_DIR}/rex"
  elif command -v rex >/dev/null 2>&1; then
    rex=$(command -v rex)
  elif [[ -x "/Applications/Rex.app/Contents/Helpers/Rex Server.rex/Contents/MacOS/rex" ]]; then
    rex="/Applications/Rex.app/Contents/Helpers/Rex Server.rex/Contents/MacOS/rex"
  fi

  mkdir -p -- "$dir" || return

  if (( mac_app )); then
    "$HOME/.dotfiles/bin/init-mac-app" "$dir" || return
  fi

  if [[ -n $rex ]] && {
    [[ -n ${REX_BLOCK:-} || -n ${REX_SERVER:-} || ${TERM_PROGRAM:-} == rex ]] \
    || { [[ -z ${HERDR_ENV:-} && -z ${HERDR_SOCKET_PATH:-} && -z ${HERDR_ACTIVE_WORKSPACE_ID:-} ]] && "$rex" whoami >/dev/null 2>&1; }
  }; then
    local session_id
    session_id=$("$rex" new "$label" -c "$dir" --json | jq -er '.session_id') || return
    "$rex" do session.select "session_id=$session_id" >/dev/null 2>&1 \
      || print -u2 "Created Rex session $label ($session_id). Enable Remote Control in Rex Settings -> General to auto-switch."
    return 0
  fi

  if [[ -n ${HERDR_ENV:-} || -n ${HERDR_SOCKET_PATH:-} || -n ${HERDR_ACTIVE_WORKSPACE_ID:-} ]]; then
    "$herdr" workspace create --cwd "$dir" --label "$label" --focus || return
    if [[ -n ${TMUX:-} && $(tmux display-message -p '#{socket_path}' 2>/dev/null) == */herdr-popup ]]; then
      tmux detach-client
    fi
    return 0
  fi

  if "$herdr" status server >/dev/null 2>&1; then
    "$herdr" workspace create --cwd "$dir" --label "$label" --focus
    return
  fi

  (cd -- "$dir" && "$herdr")
}

# PATH
export PATH="/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin":$PATH
export PATH="/opt/homebrew/bin:/opt/homebrew/sbin:$PATH"
export PATH="/Applications/kitty.app/Contents/MacOS":$PATH # makes kitty command work
if [[ -n ${REX_BIN_DIR:-} ]]; then
  export PATH="$REX_BIN_DIR:$PATH"
elif [[ -d "/Applications/Rex.app/Contents/Helpers/Rex Server.rex/Contents/MacOS" ]]; then
  export PATH="/Applications/Rex.app/Contents/Helpers/Rex Server.rex/Contents/MacOS:$PATH"
fi
export PATH="$HOME/.local/bin":$PATH
export PATH="$HOME/bin":$PATH
export PATH="$HOME/.composer/vendor/bin":$PATH
export PATH="$HOME/.config/composer/vendor/bin":$PATH
export PATH="$HOME/.dotfiles/bin":$PATH
export PATH="$HOME/.cargo/bin":$PATH

# lazygit
export XDG_CONFIG_HOME="$HOME/.config"

# fzf config
export FZF_DEFAULT_COMMAND="fd --exclude 'node_modules'"
export FZF_CTRL_T_COMMAND="fd -t f -I -E 'node_modules' -E 'vendor' . ."
export FZF_CTRL_T_OPTS="
  --prompt 'Files> '
  --header 'CTRL-D: toggle files/directories'
  --bind 'ctrl-d:transform:if [ \"\$FZF_PROMPT\" = \"Files> \" ]; then
    echo \"change-prompt(Directories> )+reload(fd -t d -I -E node_modules -E vendor . .)\"
  else
    echo \"change-prompt(Files> )+reload(fd -t f -I -E node_modules -E vendor . .)\"
  fi'"
export FZF_ALT_C_COMMAND='fd --type d --no-ignore --max-depth 1 --exclude Library . "$HOME" "$HOME/dev" "$HOME/work/zbx/branches" | while IFS= read -r dir; do printf "%s\t%s\n" "~${dir#"$HOME"}" "$dir"; done'
export FZF_ALT_C_OPTS="--delimiter '\t' --with-nth 1 --accept-nth 2 --cycle"

# CTRL-Y to copy the command into clipboard using pbcopy
export FZF_CTRL_R_OPTS="
  --bind 'ctrl-y:execute-silent(echo -n {2..} | pbcopy)+abort'
  --color header:italic
  --header 'Press CTRL-Y to copy command into clipboard'"


# Herd injected PHP binary.
export PATH="/Users/mbp-greg/Library/Application Support/Herd/bin/":$PATH


# Herd injected PHP 8.2 configuration.
export HERD_PHP_82_INI_SCAN_DIR="/Users/mbp-greg/Library/Application Support/Herd/config/php/82/"


# Herd injected PHP 7.4 configuration.
export HERD_PHP_74_INI_SCAN_DIR="/Users/mbp-greg/Library/Application Support/Herd/config/php/74/"


export PATH="/Applications/Docker.app/Contents/Resources/bin:$PATH"

# bun completions
[ -s "/Users/gregg/.bun/_bun" ] && source "/Users/gregg/.bun/_bun"

# bun
export BUN_INSTALL="$HOME/.bun"
export PATH="$BUN_INSTALL/bin:$PATH"

# herdr tab auto-naming (see ~/.dotfiles/herdr/plugins/tab-autoname).
# Names the current tab after the running command, tmux-style.
[[ -n ${HERDR_PANE_ID:-} ]] && source "$HOME/.dotfiles/herdr/plugins/tab-autoname/hook.zsh"

case ${REX_START_APP:-${HERDR_START_APP:-}} in
  nvim) unset REX_START_APP HERDR_START_APP; nvim ;;
  opencode) unset REX_START_APP HERDR_START_APP; opencode ;;
  lazygit) unset REX_START_APP HERDR_START_APP; lazygit ;;
  zbx-hub) unset REX_START_APP HERDR_START_APP; "$HOME/.dotfiles/bin/zbx-hub" ;;
esac


# Added by Antigravity CLI installer
export PATH="/Users/grigorijs.grigorjevs/.local/bin:$PATH"

ldiff() {
      local branch ver base merge_base
      branch=$(git branch --show-current) || return
      ver="${branch##*-}"

      # Fast path: ZBX-XXXXX-7.0 / feature/ZBX-XXXXX-7.4 -> origin/release/<ver>
      if [[ -n $ver ]] && git rev-parse --verify --quiet "origin/release/$ver" >/dev/null; then
        base="origin/release/$ver"
      else
        # Fallback (e.g. -7.5 -> origin/master, custom branch names, or other repos):
        # pick the base branch with the fewest commits ahead of it
        local ref count best_count=999999999
        for ref in ${(f)"$(git for-each-ref --format='%(refname:short)' \
          refs/remotes/origin/HEAD refs/remotes/origin/master refs/remotes/origin/main 'refs/remotes/origin/release/*')"}; do
          count=$(git rev-list --count "$ref..HEAD" 2>/dev/null) || continue
          if (( count < best_count )); then
            best_count=$count
            base=$ref
          fi
        done
      fi

      if [[ -z $base ]]; then
        echo "Could not determine base branch" >&2
        return 1
      fi

      merge_base=$(git merge-base "$base" HEAD) || return
      echo "Base: $base (${merge_base:0:10}..HEAD)"
      lumen diff "$@" "$merge_base..HEAD"
}

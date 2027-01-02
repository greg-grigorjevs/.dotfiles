{
  description = "My Darwin system flake";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    nix-darwin = {
      url = "github:LnL7/nix-darwin/master";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    home-manager = {
      url = "github:nix-community/home-manager";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    # Pinned for Kanata (< 1.13), matched with VirtualHIDDevice 6.2.0.
    nixpkgs-latest.url = "github:NixOS/nixpkgs/a84ebe20c6bc2ecbcfb000a50776219f48d134cc";
    zlib-cli = {
      url = "github:greg-grigorjevs/zlib";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nix-darwin, nixpkgs, home-manager, nixpkgs-latest, zlib-cli }:
    let
      system = "aarch64-darwin";
      karabinerDriverVersion = "6.2.0";

      user =
        let
          sudoUser = builtins.getEnv "SUDO_USER";
          currentUser = if sudoUser != "" then sudoUser else builtins.getEnv "USER";
        in
        if currentUser == "" || currentUser == "root" then
          throw "Cannot determine a non-root user. Run as your normal user with --impure (sudo is supported)."
        else
          currentUser;

      homeDir = "/Users/${user}";
      kanata = nixpkgs-latest.legacyPackages.${system}.kanata;

      configuration = { pkgs, ... }:
        let
          karabinerDriver = pkgs.fetchurl {
            url = "https://github.com/pqrs-org/Karabiner-DriverKit-VirtualHIDDevice/releases/download/v${karabinerDriverVersion}/Karabiner-DriverKit-VirtualHIDDevice-${karabinerDriverVersion}.pkg";
            hash = "sha256-noxGI58HSBYSQeQkRIV5ASJOXIL1tYoXMd9McL8HNqg=";
          };
          karabinerManager = "/Applications/.Karabiner-VirtualHIDDevice-Manager.app/Contents/MacOS/Karabiner-VirtualHIDDevice-Manager";
          karabinerPlist = "/Library/Application Support/org.pqrs/Karabiner-DriverKit-VirtualHIDDevice/Applications/Karabiner-VirtualHIDDevice-Daemon.app/Contents/Info.plist";
        in
        {
          # Nix & platform
          nix.settings.experimental-features = "nix-command flakes";
          nixpkgs.hostPlatform = system;
          ids.gids.nixbld = 350;

          system.configurationRevision = self.rev or self.dirtyRev or null;
          system.stateVersion = 4;
          system.primaryUser = user;
          users.users.${user}.home = homeDir;

          # Shell & fonts
          programs.zsh = {
            enable = true;
            enableGlobalCompInit = false;
          };
          fonts.packages = [ pkgs.nerd-fonts.sauce-code-pro ];

          # Security & keyboard
          security.sudo.extraConfig = ''
            ${user} ALL=(ALL) NOPASSWD: ${kanata}/bin/kanata, \
            /usr/bin/launchctl start org.nixos.kanata, \
            /usr/bin/launchctl stop org.nixos.kanata, \
            ${karabinerManager}
          '';

          security.pam.services.sudo_local = {
            enable = true;
            reattach = true;
            touchIdAuth = true;
            watchIdAuth = true;
          };

          system.keyboard = {
            enableKeyMapping = true;
            remapCapsLockToControl = true;
          };

          # macOS defaults
          system.defaults = {
            CustomUserPreferences."com.apple.symbolichotkeys".AppleSymbolicHotKeys = {
              "32".enabled = false; # Control-Up: Mission Control
              "35".enabled = false; # Control-Down: Application windows
              "79".enabled = false; # Control-Left: Move left a space
              "81".enabled = false; # Control-Right: Move right a space
            };

            dock = {
              autohide = true;
              autohide-delay = 0.0;
              mru-spaces = false;
              magnification = true;
              largesize = 86;
              scroll-to-open = true;
            };

            finder = {
              AppleShowAllExtensions = true;
              FXPreferredViewStyle = "Nlsv";
              AppleShowAllFiles = true;
              ShowPathbar = true;
            };

            magicmouse.MouseButtonMode = "TwoButton";
            screencapture.location = "~/Desktop/screenshots";

            NSGlobalDomain = {
              AppleInterfaceStyle = "Dark";
              AppleScrollerPagingBehavior = true;
              NSAutomaticSpellingCorrectionEnabled = false;
            };

            controlcenter = {
              BatteryShowPercentage = true;
              Bluetooth = true;
              Sound = true;
            };
          };

          # Launch daemons (Karabiner driver is installed by preActivation below)
          launchd.daemons = {
            karabiner-daemon.serviceConfig = {
              Program = "/Library/Application Support/org.pqrs/Karabiner-DriverKit-VirtualHIDDevice/Applications/Karabiner-VirtualHIDDevice-Daemon.app/Contents/MacOS/Karabiner-VirtualHIDDevice-Daemon";
              KeepAlive = true;
              RunAtLoad = true;
            };

            # Manually grant Kanata Input Monitoring permission after first build.
            kanata.serviceConfig = {
              ProgramArguments = [
                "${homeDir}/.nix-profile/bin/kanata"
                "-c"
                "${homeDir}/.dotfiles/kmonad/kanata.kbd"
              ];
              KeepAlive = false;
              RunAtLoad = true;
              StandardOutPath = "${homeDir}/kanata.stdout.log";
              StandardErrorPath = "${homeDir}/kanata.stderr.log";
            };
          };

          system.activationScripts.preActivation.text = ''
            if [ -d /Applications/Karabiner-Elements.app ]; then
              echo "Uninstall Karabiner-Elements first: its updater can replace the pinned VirtualHIDDevice driver." >&2
              echo "See ~/.dotfiles/nix/README.md (Kanata driver)." >&2
              exit 1
            fi

            karabinerPlist="${karabinerPlist}"
            if [ -e "$karabinerPlist" ]; then
              karabinerVersion=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$karabinerPlist")
              if [ "$karabinerVersion" != "${karabinerDriverVersion}" ]; then
                echo "VirtualHIDDevice $karabinerVersion is installed; Kanata requires the pinned ${karabinerDriverVersion} driver." >&2
                echo "Uninstall the existing driver and reboot before rebuilding. See ~/.dotfiles/nix/README.md (Kanata driver)." >&2
                exit 1
              fi
            else
              /usr/sbin/installer -pkg "${karabinerDriver}" -target /
              karabinerVersion=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$karabinerPlist")
              if [ "$karabinerVersion" != "${karabinerDriverVersion}" ]; then
                echo "VirtualHIDDevice installation did not produce version ${karabinerDriverVersion}." >&2
                exit 1
              fi
            fi
          '';

          system.activationScripts.postActivation.text = ''
            "${karabinerManager}" forceActivate
          '';

          # Homebrew (must be installed separately)
          homebrew = {
            enable = true;
            # Adopt pre-existing /Applications bundles instead of aborting activation.
            onActivation.extraEnv.HOMEBREW_CASK_OPTS = "--adopt";
            casks = [
              "appcleaner"
              "hammerspoon"
              "insomnia"
              "kitty"
              "obsidian"
              "transmission"
              "vlc"
            ];
            brews = [
              "composer"
              "php"
              "xcbeautify"
              "xcode-build-server"
              "xcp"
            ];
          };
        };

      home-config = { config, lib, pkgs, ... }:
        let
          link = rel: config.lib.file.mkOutOfStoreSymlink "${homeDir}/.dotfiles/${rel}";
          homeSyncScript = pkgs.writeShellScript "nix-home-sync" ''
            set -euo pipefail
            repo="${homeDir}/.dotfiles"
            git="${pkgs.git}/bin/git"

            before=$("$git" -C "$repo" rev-parse HEAD)
            if ! "$git" -C "$repo" pull --ff-only --quiet; then
              echo "$(date '+%Y-%m-%d %H:%M:%S') git pull --ff-only failed; skipping switch"
              exit 0
            fi
            after=$("$git" -C "$repo" rev-parse HEAD)

            if [ "$before" = "$after" ]; then
              exit 0
            fi

            if ! "$git" -C "$repo" diff --name-only "$before" "$after" | /usr/bin/grep -qE '^nix/(flake\.nix|flake\.lock)$'; then
              exit 0
            fi

            echo "$(date '+%Y-%m-%d %H:%M:%S') nix inputs changed ($before -> $after); running home-manager switch"
            exec "${homeDir}/.nix-profile/bin/home-manager" switch --flake "$repo/nix#default" --impure
          '';
        in
        {
          home = {
            username = user;
            homeDirectory = homeDir;
            stateVersion = "24.05";

            packages = with pkgs; [
              zlib-cli.packages.${system}.default
              ansible
              atac
              bat
              btop
              cargo
              delta
              difftastic
              eza
              fd
              fzf
              gcc
              git
              kanata
              lazygit
              neovim
              nodejs_24
              prettier
              prettierd
              ripgrep
              sesh
              starship
              tmux
              tree
              tree-sitter
              worktrunk
              yarn
              yazi
              zoxide
            ];

            file = {
              ".zshrc".source = link "zsh/.zshrc";
              ".tmux.conf".source = link "tmux/.tmux.conf";
              ".hammerspoon".source = link "hammerspoon/.hammerspoon";
              ".config/git/.gitignore".source = link "git/.config/git/.gitignore";
              ".config/herdr/config.toml".source = link "herdr/.config/herdr/config.toml";
              ".config/kitty".source = link "kitty/.config/kitty";
              ".config/lazygit".source = link "lazygit/.config/lazygit";
              ".config/nomouse/settings.json".source = link "nomouse/.config/nomouse/settings.json";
              ".config/nvim".source = link "nvim/.config/nvim";
              ".config/opencode".source = link "opencode";
              ".config/rex".source = link "rex/.config/rex";
              ".config/sesh/sesh.toml".source = link "sesh/.config/sesh/sesh.toml";
              ".config/starship.toml".source = link "starship/.config/starship.toml";
              ".config/yazi".source = link "yazi";
              ".config/zlib/config.json".source = link "zlib/config.json";
              ".gemini/config/rules".source = link "gemini/.gemini/config/rules";
            };

            activation = {
              createScreenshotsFolder = lib.hm.dag.entryAfter [ "writeBoundary" ] ''
                $DRY_RUN_CMD mkdir -p "$HOME/Desktop/screenshots"
              '';

              rexPreferences = lib.hm.dag.entryAfter [ "writeBoundary" ] ''
                $DRY_RUN_CMD ${pkgs.python3}/bin/python3 "${homeDir}/.dotfiles/rex/sync-prefs" apply
              '';

              setupDevSigning = lib.hm.dag.entryAfter [ "writeBoundary" ] ''
                if [ -x "${homeDir}/.dotfiles/bin/setup-dev-signing" ]; then
                  $DRY_RUN_CMD env HOME="${homeDir}" KEYCHAIN="${homeDir}/Library/Keychains/login.keychain-db" "${homeDir}/.dotfiles/bin/setup-dev-signing" || echo "Warning: setup-dev-signing did not finish; run ~/.dotfiles/bin/setup-dev-signing manually." >&2
                fi
              '';

              setupGitRepos = lib.hm.dag.entryAfter [ "writeBoundary" ] ''
                $DRY_RUN_CMD mkdir -p "$HOME/dev"
                git="${pkgs.git}/bin/git"
                dotfiles="$HOME/.dotfiles"
                dotfilesRemote="git@github.com:greg-grigorjevs/.dotfiles.git"

                # Keep ~/.gitconfig unmanaged so machine-local overrides win over
                # the nix-managed ~/.config/git/config.
                if [ ! -e "$HOME/.gitconfig" ]; then
                  $DRY_RUN_CMD sh -c 'printf "%s\n" "# Machine-local git config. Not managed by nix; overrides ~/.config/git/config." > "$1"' _ "$HOME/.gitconfig"
                fi

                # Only set repo-local identity if unset, preserving per-machine values.
                $git -C "$dotfiles" config --local --get user.name >/dev/null 2>&1 || $DRY_RUN_CMD $git -C "$dotfiles" config user.name "Greg Grigorjevs"
                $git -C "$dotfiles" config --local --get user.email >/dev/null 2>&1 || $DRY_RUN_CMD $git -C "$dotfiles" config user.email "ggrigorjevs@icloud.com"

                currentRemote=$($git -C "$dotfiles" remote get-url origin 2>/dev/null || true)
                if [ "$currentRemote" != "$dotfilesRemote" ]; then
                  $DRY_RUN_CMD $git -C "$dotfiles" remote set-url origin "$dotfilesRemote"
                fi

                if [ ! -d "$HOME/ansible" ]; then
                  $DRY_RUN_CMD $git clone "https://github.com/greg-grigorjevs/ansible" "$HOME/ansible"
                  $DRY_RUN_CMD $git -C "$HOME/ansible" config user.name "Greg Grigorjevs"
                  $DRY_RUN_CMD $git -C "$HOME/ansible" config user.email "ggrigorjevs@icloud.com"
                fi
              '';
            };
          };

          programs = {
            home-manager.enable = true;

            fzf = {
              enable = true;
              enableZshIntegration = true;
            };

            zsh = {
              enable = true;
              completionInit = "autoload -U compinit && compinit -C";
              dotDir = "${homeDir}/.config/nixzsh";
              history.path = "${homeDir}/.zsh_history";
              syntaxHighlighting.enable = true;
              initContent = ''
                source ~/.zshrc
              '';
            };

            git = {
              enable = true;
              settings = {
                user = {
                  name = "Greg Grigorjevs";
                  email = "ggrigorjevs@icloud.com";
                };
                init.defaultBranch = "master";
                pull.rebase = true;
                push.default = "upstream";
                core.excludesfile = "~/.config/git/.gitignore";
                rebase.autostash = true;
              };
              includes = [
                {
                  condition = "gitdir:~/work/zbx/";
                  contents = {
                    user = {
                      name = "Grigorijs Grigorjevs";
                      email = "grigorijs.grigorjevs@zabbix.com";
                    };
                  };
                }
              ];
            };

            starship.enable = true;
          };

          launchd.agents.nix-home-sync = {
            enable = true;
            config = {
              ProgramArguments = [ "${homeSyncScript}" ];
              StartInterval = 3600;
              RunAtLoad = false;
              EnvironmentVariables = {
                HOME = homeDir;
                USER = user;
                PATH = "${homeDir}/.nix-profile/bin:/nix/var/nix/profiles/default/bin:/usr/bin:/bin:/usr/sbin:/sbin";
              };
              StandardOutPath = "${homeDir}/Library/Logs/nix-home-sync.log";
              StandardErrorPath = "${homeDir}/Library/Logs/nix-home-sync.log";
            };
          };
        };
    in
    {
      darwinConfigurations."default" = nix-darwin.lib.darwinSystem {
        inherit system;
        modules = [ configuration ];
      };

      homeConfigurations."default" = home-manager.lib.homeManagerConfiguration {
        pkgs = nixpkgs.legacyPackages.${system};
        modules = [ home-config ];
      };

      # Expose the package set for convenience.
      darwinPackages = self.darwinConfigurations."default".pkgs;
    };
}

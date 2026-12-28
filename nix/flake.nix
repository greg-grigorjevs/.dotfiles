{
  description = "My Darwin system flake";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    nixpkgs-stable.url = "github:NixOS/nixpkgs/nixpkgs-24.11-darwin";
    nix-darwin.url = "github:LnL7/nix-darwin/master";
    nix-darwin.inputs.nixpkgs.follows = "nixpkgs";
    home-manager = {
      url = "github:nix-community/home-manager";
      inputs.nixpkgs.follows = "nixpkgs";
    };

    nixpkgs-latest.url = "github:NixOS/nixpkgs/a84ebe20c6bc2ecbcfb000a50776219f48d134cc";
    zlib-cli.url = "github:greg-grigorjevs/zlib";
  };

  outputs = inputs@{ self, nix-darwin, nixpkgs, home-manager, nixpkgs-stable, nixpkgs-latest, zlib-cli }:
    let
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
      system = "aarch64-darwin";
      karabinerDriverVersion = "6.2.0";

      overlays = [
        (final: prev: {
          latest = import nixpkgs-latest {
            system = prev.system;
            config.allowUnfree = true;
          };

          stable = import nixpkgs-stable {
            system = prev.system;
            config.allowUnfree = true;
          };
        })
      ];

      configuration = { pkgs, ... }:
        let
          karabinerDriver = pkgs.fetchurl {
            url = "https://github.com/pqrs-org/Karabiner-DriverKit-VirtualHIDDevice/releases/download/v${karabinerDriverVersion}/Karabiner-DriverKit-VirtualHIDDevice-${karabinerDriverVersion}.pkg";
            hash = "sha256-noxGI58HSBYSQeQkRIV5ASJOXIL1tYoXMd9McL8HNqg=";
          };
        in
        rec {
        # List packages installed in system profile. To search by name, run:
        # $ nix-env -qaP | grep wget
        environment.systemPackages =
          [
          ];

        security.sudo.extraConfig = ''
          ${user} ALL=(ALL) NOPASSWD: ${pkgs.latest.kanata}/bin/kanata, \
          /usr/bin/launchctl start org.nixos.kanata, \
          /usr/bin/launchctl stop org.nixos.kanata, \
          /Applications/.Karabiner-VirtualHIDDevice-Manager.app/Contents/MacOS/Karabiner-VirtualHIDDevice-Manager
        '';
        nixpkgs.overlays = overlays;

        fonts.packages = [ pkgs.nerd-fonts.sauce-code-pro ];
        ids.gids.nixbld = 350;


        system.keyboard = {
          enableKeyMapping = true;
          remapCapsLockToControl = true;
        };

        nix.settings.experimental-features = "nix-command flakes";
        programs.zsh = {
          enable = true; # default shell on catalina
          enableGlobalCompInit = false;
        };
        system.configurationRevision = self.rev or self.dirtyRev or null;
        system.stateVersion = 4;
        nixpkgs.hostPlatform = "aarch64-darwin";

        security.pam.services.sudo_local = {
          enable = true;
          reattach = true;
          touchIdAuth = true;
          watchIdAuth = true;
        };

        system.primaryUser = user;
        users.users.${user}.home = homeDir;
        home-manager.backupFileExtension = "backup";
        # nix.configureBuildUsers = true;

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
            # InitialKeyRepeat = 100;
            # KeyRepeat = 3;
            NSAutomaticSpellingCorrectionEnabled = false;
          };
          controlcenter = {
            BatteryShowPercentage = true;
            Bluetooth = true;
            Sound = true;
          };
          # screensaver.askForPasswordDelay = 10;
        };

        # The pinned macOS installer provides the Karabiner daemon.
        launchd.daemons = {
          karabiner-daemon = {
            serviceConfig = {
              Program = "/Library/Application Support/org.pqrs/Karabiner-DriverKit-VirtualHIDDevice/Applications/Karabiner-VirtualHIDDevice-Daemon.app/Contents/MacOS/Karabiner-VirtualHIDDevice-Daemon";
              KeepAlive = true;
              RunAtLoad = true;
            };

          };
          # manually add kanata binary to Input Monitoring after first build
          kanata = {
            serviceConfig = {
              ProgramArguments = [
                "/Users/${user}/.nix-profile/bin/kanata"
                "-c"
                "/Users/${user}/.dotfiles/kmonad/kanata.kbd"
                # "-d"
                # "-t"
              ];
              KeepAlive = false;
              RunAtLoad = true;
              StandardOutPath = "/Users/${user}/kanata.stdout.log"; # Change to user dir
              StandardErrorPath = "/Users/${user}/kanata.stderr.log";
            };
          };
        };

        launchd.user.agents = { };

        system.activationScripts.preActivation.text = ''
          if [ -d /Applications/Karabiner-Elements.app ]; then
            echo "Uninstall Karabiner-Elements first: its updater can replace the pinned VirtualHIDDevice driver." >&2
            echo "See ~/.dotfiles/nix/README.md (Kanata driver)." >&2
            exit 1
          fi

          karabinerPlist="/Library/Application Support/org.pqrs/Karabiner-DriverKit-VirtualHIDDevice/Applications/Karabiner-VirtualHIDDevice-Daemon.app/Contents/Info.plist"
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
          /Applications/.Karabiner-VirtualHIDDevice-Manager.app/Contents/MacOS/Karabiner-VirtualHIDDevice-Manager forceActivate
        '';

        # Homebrew needs to be installed on its own!
        homebrew.enable = true;
        homebrew.casks = [
          "kitty"
          "hammerspoon"
          #  "monitorcontrol"
          "insomnia"
          # "docker"
          "obsidian"
          # "google-chrome"
          # "raycast"
          "vlc"
          "transmission"
          "appcleaner"
          #  "microsoft-teams"
          #  "microsoft-outlook"
        ];

        homebrew.brews = [
          "php"
          "composer"
          "xcode-build-server"
          "xcbeautify"
          "xcp"
        ];

        homebrew.masApps = {
          #  "Amphetamine" = 937984704; # App Store ID for Amphetamine
        };
      };

      home-config = { config, lib, pkgs, stable-pkgs, unstable-pkgs, pkgs-latest, ... }:
        let
          inherit (config.lib.file) mkOutOfStoreSymlink;
        in
        {
          home.username = user;
          home.homeDirectory = homeDir;
          home.stateVersion = "24.05"; # Please read the comment before changing.

          # Makes sense for user specific applications that shouldn't be available system-wide
          home.packages = with pkgs; [
            zlib-cli.packages.${pkgs.stdenv.hostPlatform.system}.default
            ansible
            atac
            bat
            eza
            television
            zoxide
            sesh
            worktrunk
            delta
            difftastic
            neovim
            ripgrep
            lazygit
            tmux
            prettier
            prettierd
            starship
            nodejs_24
            yarn
            fd
            fzf
            gcc
            cargo
            tree-sitter
            tree
            yazi
            btop
            git
            latest.kanata
          ];

          # Home Manager is pretty good at managing dotfiles. The primary way to manage
          # plain files is through 'home.file'.
          home.file = {
            ".config/git/.gitignore".source = mkOutOfStoreSymlink "${homeDir}/.dotfiles/git/.config/git/.gitignore";
            ".zshrc".source = mkOutOfStoreSymlink "${homeDir}/.dotfiles/zsh/.zshrc";
            ".config/lazygit".source = mkOutOfStoreSymlink "${homeDir}/.dotfiles/lazygit/.config/lazygit";
            ".config/starship.toml".source = mkOutOfStoreSymlink "${homeDir}/.dotfiles/starship/.config/starship.toml";
            ".config/yazi".source = mkOutOfStoreSymlink "${homeDir}/.dotfiles/yazi";
            ".config/nvim".source = mkOutOfStoreSymlink "${homeDir}/.dotfiles/nvim/.config/nvim";
            ".config/kitty".source = mkOutOfStoreSymlink "${homeDir}/.dotfiles/kitty/.config/kitty";
            ".config/opencode".source = mkOutOfStoreSymlink "${homeDir}/.dotfiles/opencode";
            ".config/zlib/config.json".source = mkOutOfStoreSymlink "${homeDir}/.dotfiles/zlib/config.json";
            ".config/herdr/config.toml".source = mkOutOfStoreSymlink "${homeDir}/.dotfiles/herdr/.config/herdr/config.toml";
            ".config/sesh/sesh.toml".source = mkOutOfStoreSymlink "${homeDir}/.dotfiles/sesh/.config/sesh/sesh.toml";
            ".config/rex".source = mkOutOfStoreSymlink "${homeDir}/.dotfiles/rex/.config/rex";
            ".hammerspoon".source = mkOutOfStoreSymlink "${homeDir}/.dotfiles/hammerspoon/.hammerspoon";
            ".tmux.conf".source = mkOutOfStoreSymlink "${homeDir}/.dotfiles/tmux/.tmux.conf";
            ".gemini/config/rules".source = mkOutOfStoreSymlink "${homeDir}/.dotfiles/gemini/.gemini/config/rules";
          };

          # Add an activation script to create the screenshots folder
          home.activation = {
            createScreenshotsFolder = lib.hm.dag.entryAfter [ "writeBoundary" ] ''
              $DRY_RUN_CMD mkdir -p $HOME/Desktop/screenshots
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
              mkdir -p $HOME/dev
              mygithub="https://github.com/greg-grigorjevs/"
              git="${pkgs.git}/bin/git"

              # Create ~/.gitconfig once if missing. This file is NOT managed
              # by nix: machine-specific overrides go here (it wins over the
              # nix-managed ~/.config/git/config), and `git config --global`
              # writes land here instead of clobbering the nix store symlink
              # at ~/.config/git/config.
              if [ ! -e $HOME/.gitconfig ]; then
                $DRY_RUN_CMD sh -c 'printf "%s\n" "# Machine-local git config. Not managed by nix; overrides ~/.config/git/config." > $HOME/.gitconfig'
              fi

              # Only set the repo-local identity if it is not set yet, so
              # per-machine customizations survive rebuilds.
              $git -C $HOME/.dotfiles config --local --get user.name >/dev/null 2>&1 || $git -C $HOME/.dotfiles config user.name "Greg Grigorjevs"
              $git -C $HOME/.dotfiles config --local --get user.email >/dev/null 2>&1 || $git -C $HOME/.dotfiles config user.email "ggrigorjevs@icloud.com"
              $git -C $HOME/.dotfiles remote set-url origin git@github.com:greg-grigorjevs/.dotfiles.git

              if [ ! -d $HOME/ansible ]; then
                $git clone $mygithub/ansible $HOME/ansible
                $git -C $HOME/ansible config user.name "Greg Grigorjevs"
                $git -C $HOME/ansible config user.email "ggrigorjevs@icloud.com"
              fi
            '';
          };

          home.sessionVariables = { };

          home.sessionPath = [
          ];
          programs.home-manager.enable = true;

          programs.fzf.enable = true;
          programs.fzf.enableZshIntegration = true;

          programs.zsh = {
            enable = true;
            completionInit = "autoload -U compinit && compinit -C";
            dotDir = "${homeDir}/.config/nixzsh";
            history.path = "${homeDir}/.zsh_history";
            syntaxHighlighting.enable = true;
            initExtra = ''
              source ~/.zshrc
            '';
          };

          programs.git = {
            enable = true;
            # Defaults for every machine. To customize on a specific machine,
            # edit ~/.gitconfig instead (not managed by nix, and it takes
            # precedence over this file).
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
            # Work identity for Zabbix repos. Includes are appended after the
            # settings above, so they take precedence inside ~/work/zbx (and
            # only there). Note: values in the machine-local ~/.gitconfig are
            # read last, so a personal user.* override there would still win.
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

          programs.starship = {
            enable = true;
          };
        };
    in
    {
      darwinConfigurations."default" = nix-darwin.lib.darwinSystem rec {
        system = "aarch64-darwin";
        modules = [
          configuration
          home-manager.darwinModules.home-manager
          {
            home-manager.useGlobalPkgs = true;
            # changing this to false fixed installed packages not available
            # why ? 
            home-manager.useUserPackages = false;
            home-manager.backupFileExtension = "backup";
            # home-manager.users.${user} = import ./home.nix;
            home-manager.users.${user} = home-config;
          }
        ];
      };

      # Expose the package set, including overlays, for convenience.
      darwinPackages = self.darwinConfigurations."default".pkgs;
    };
}

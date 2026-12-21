%global debug_package %{nil}

Name:           axtext
Version:        %{axtext_version}
Release:        %{axtext_release}%{?dist}
Summary:        Desktop text and code editor
License:        LicenseRef-MITNC-1.0
URL:            https://github.com/xinalbert/axtext

# The Linux backend loads these libraries at runtime.
Requires:       fontconfig
Requires:       libX11, libXcursor, libXi, libXrandr
Requires:       libwayland-client, libwayland-cursor, libwayland-egl
Requires:       libxkbcommon, libxkbcommon-x11
Requires:       libglvnd-egl, libglvnd-glx, mesa-libEGL, mesa-libGL, mesa-dri-drivers

%description
axtext is a desktop text and code editor with tabs, split panes,
multi-caret editing, regular expression search and TextMate highlighting.

%install
install -Dm755 "%{axtext_binary}" "%{buildroot}%{_bindir}/axtext"
install -Dm644 "%{axtext_source}/LICENSE" "%{buildroot}%{_licensedir}/axtext/LICENSE"
install -Dm644 "%{axtext_source}/assets/file-icons/LICENSE" \
    "%{buildroot}%{_licensedir}/axtext/catppuccin-icons.txt"
install -d "%{buildroot}%{_datadir}/axtext"
cp -R "%{axtext_source}/fonts" "%{axtext_source}/grammars" "%{buildroot}%{_datadir}/axtext/"
find "%{buildroot}%{_datadir}/axtext" -type f -exec chmod 0644 {} +

%files
%license %dir %{_licensedir}/axtext
%license %{_licensedir}/axtext/LICENSE
%license %{_licensedir}/axtext/catppuccin-icons.txt
%{_bindir}/axtext
%{_datadir}/axtext/

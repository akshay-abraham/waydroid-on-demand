# Dependency and interface checks

- zbus 5.19 interface method order: use spawn=false, never perform D-Bus calls from
  interface methods. Enqueue work to the single controller loop instead.
  https://docs.rs/zbus/5.19.0/zbus/attr.interface.html
- KDE reports resourceClass, desktopFileName, windowAdded and windowRemoved.
  https://develop.kde.org/docs/plasma/kwin/api/
- KWin exposes QTimer and /Scripting/Script<ID> to scripting.
  https://invent.kde.org/plasma/kwin/-/blob/master/src/scripting/scripting.cpp
- Waydroid's app IDs are waydroid.<Android package>, or Waydroid for the shared UI.
  https://github.com/waydroid/android_hardware_waydroid/blob/lineage-20/hwcomposer/wayland-hwc.cpp
- Waydroid's native app launch waits for user unlock when creating a session.
  Existing sessions are reused. Its CLI process can therefore remain alive until
  session stop; a successful spawn is not proof that an app window exists.
  /usr/lib/waydroid/tools/actions/app_manager.py
  /usr/lib/waydroid/tools/services/user_manager.py

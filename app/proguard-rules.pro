# Release is minified (the toolchain turns on R8 and resource shrinking).
# BoltFFI's jni_glue.c binds Java_vitapmate_core_Native_* and resolves callback bridges and
# BoltFfiErrorBufferException by exact class/method name via JNI FindClass / GetStaticMethodID.
-keep class vitapmate.core.Native { *; }
-keep class vitapmate.core.*Callbacks { *; }
-keep class vitapmate.core.BoltFfiErrorBufferException { <init>(byte[]); }

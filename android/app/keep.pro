# Called by name from the engine.
-keepclassmembers class app.electromagnet.Engine {
    static int open(java.lang.String, java.lang.String, boolean);
    static int delete(java.lang.String, java.lang.String, boolean);
}

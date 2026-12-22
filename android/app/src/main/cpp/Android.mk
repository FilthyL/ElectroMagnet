LOCAL_PATH := $(call my-dir)

include $(CLEAR_VARS)
LOCAL_MODULE := node
LOCAL_SRC_FILES := $(NODE_DIR)/bin/$(TARGET_ARCH_ABI)/libnode.so
LOCAL_EXPORT_C_INCLUDES := $(NODE_DIR)/include/node
include $(PREBUILT_SHARED_LIBRARY)

include $(CLEAR_VARS)
LOCAL_MODULE := engine
LOCAL_SRC_FILES := engine.cpp
LOCAL_SHARED_LIBRARIES := node
LOCAL_LDLIBS := -llog
include $(BUILD_SHARED_LIBRARY)

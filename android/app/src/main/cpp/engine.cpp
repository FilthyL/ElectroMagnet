// Starts Node.js inside the app and passes what it prints to the system log.
#include <jni.h>
#include <android/log.h>
#include <unistd.h>
#include <pthread.h>
#include <cstdio>
#include <string>
#include <vector>
#include "node.h"

static int out[2];

static void *copy_output(void *) {
    FILE *in = fdopen(out[0], "r");
    char line[1024];
    while (in && fgets(line, sizeof line, in)) __android_log_write(ANDROID_LOG_INFO, "engine", line);
    return nullptr;
}

extern "C" JNIEXPORT jint JNICALL Java_app_electromagnet_Engine_run(JNIEnv *env, jclass, jobjectArray args) {
    if (pipe(out) == 0) {
        dup2(out[1], STDOUT_FILENO);
        dup2(out[1], STDERR_FILENO);
        pthread_t thread;
        if (pthread_create(&thread, nullptr, copy_output, nullptr) == 0) pthread_detach(thread);
    }
    // Node expects its arguments one after another in a single block of memory.
    std::string block;
    std::vector<size_t> starts;
    for (jsize i = 0; i < env->GetArrayLength(args); i++) {
        auto arg = static_cast<jstring>(env->GetObjectArrayElement(args, i));
        const char *text = env->GetStringUTFChars(arg, nullptr);
        starts.push_back(block.size());
        block.append(text).push_back('\0');
        env->ReleaseStringUTFChars(arg, text);
        env->DeleteLocalRef(arg);
    }
    std::vector<char *> argv;
    for (size_t start : starts) argv.push_back(&block[start]);
    argv.push_back(nullptr);
    return node::Start(static_cast<int>(starts.size()), argv.data());
}

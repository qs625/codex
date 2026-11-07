# 第四十四轮 config test ownership

owner_dev commitb753f0cae48a812043c7a1574110b7858983226b，base7c6361f95，
PM已Git merge。严格3文件：state_tests141行orphan副本删除；merge.rs
4行cfg(test)/path接入原merge_tests，后者仅加显式toml::Value import。
净减136行，生产算法/API/deps零变化。

shared state文件前缀与旧文件逐字一致，5项live tests保留。merge旧文件
有两段独有ConfigToml decode/MemoriesToml Some(true)断言，不直接删；
恢复原3tests执行，所有body/expected保持。hooks/types有真实cfg接线，
6/4tests不动。不是只减少测试数量，也不将shared算法测试冒充typed集成。

固定reviewer完整Final PASS独立核字节/模块/path/include/Cargo/Bazel
资源及type兼容；review先于fmt/Cargo。focused fmt PASS无改动，
shared state5+恢复merge3共8tests首次PASS，无expected/fixture调整。
config-service check2.76s、app debug29.46s PASS。CARGO_INCREMENTAL=0
串行，df13→12GiB，无cache操作。日志/tmp/config-test-ownership-
{fmt,state,merge,check,debug}.log，非阻断build warnings原样保留。

未运行Bazel，静态glob≠mod证明不算动态Bazel验证；非广域trust/hash/
诊断E2E。纯测试接线和未编译副本删除无需Capsule，无pending桌面交付。
installed仍ceb19d1d/source48e1869b8；稳定规则持久化，无新偏好，
现agent规则足够。归档与三个idle checkout同步由PM完成。
